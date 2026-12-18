//! Short-lived tokens for the Live endpoint. Minting one takes about 650 ms, so one is always
//! kept ready. Where tokens come from is behind `TokenSource`: the backend for real users,
//! a local key in development.

use crate::redact::redact;
use crate::time::utc_after;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use yozma_core::ErrorCode;
use yozma_core::ports::SttFailure;

const TOKEN_URL: &str = "https://generativelanguage.googleapis.com/v1alpha/auth_tokens";
const NEW_SESSION_WINDOW: Duration = Duration::from_secs(25 * 60);
const TOTAL_LIFETIME: Duration = Duration::from_secs(30 * 60);
/// A token this close to expiring might die between being taken and being used.
const SAFETY_MARGIN: Duration = Duration::from_secs(30);
/// Often enough that a ready token is always valid.
const REFRESH_EVERY: Duration = Duration::from_secs(20 * 60);

pub struct Token {
    value: String,
    usable_until: Instant,
}

impl Token {
    pub fn new(value: String, usable_for: Duration) -> Self {
        Self { value, usable_until: Instant::now() + usable_for }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    fn is_fresh(&self) -> bool {
        Instant::now() + SAFETY_MARGIN < self.usable_until
    }

    /// Whether it is still good at the next look, or would run out in between.
    fn outlasts_next_check(&self) -> bool {
        Instant::now() + REFRESH_EVERY + SAFETY_MARGIN < self.usable_until
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(***)")
    }
}

pub type TokenFuture = Pin<Box<dyn Future<Output = Result<Token, SttFailure>> + Send>>;

pub trait TokenSource: Send + Sync + 'static {
    fn mint(&self) -> TokenFuture;
}

/// Mints tokens with the key from the local `.env`.
pub struct LocalKeyTokens {
    key: String,
    client: reqwest::Client,
}

impl LocalKeyTokens {
    pub fn new(key: &str) -> Self {
        Self { key: key.to_string(), client: crate::net::http_client() }
    }
}

pub(crate) fn http_failure(status: u16, detail: String) -> SttFailure {
    match status {
        401 | 403 => SttFailure { code: ErrorCode::AuthExpired, try_fallback: false, detail },
        429 => SttFailure { code: ErrorCode::QuotaExceeded, try_fallback: false, detail },
        _ => SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail },
    }
}

pub(crate) fn request_failure(error: &reqwest::Error) -> SttFailure {
    let detail = redact(&error.to_string());
    if error.is_timeout() {
        SttFailure { code: ErrorCode::SttTimeout, try_fallback: false, detail }
    } else if error.is_connect() {
        SttFailure { code: ErrorCode::NetOffline, try_fallback: false, detail }
    } else {
        SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail }
    }
}

impl TokenSource for LocalKeyTokens {
    fn mint(&self) -> TokenFuture {
        let key = self.key.clone();
        let client = self.client.clone();
        Box::pin(async move {
            let body = serde_json::json!({
                "uses": 1,
                "expireTime": utc_after(TOTAL_LIFETIME),
                "newSessionExpireTime": utc_after(NEW_SESSION_WINDOW),
            });
            let response = client
                .post(TOKEN_URL)
                .header("x-goog-api-key", &key)
                .header("content-type", "application/json")
                .body(body.to_string())
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .map_err(|error| request_failure(&error))?;
            let status = response.status().as_u16();
            let bytes = response.bytes().await.map_err(|error| request_failure(&error))?;
            if status != 200 {
                return Err(http_failure(status, format!("token request answered {status}")));
            }
            let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| SttFailure {
                code: ErrorCode::SttFailed,
                try_fallback: true,
                detail: "unreadable token response".into(),
            })?;
            match value["name"].as_str() {
                Some(name) if name.starts_with("auth_tokens/") => Ok(Token::new(name.to_string(), NEW_SESSION_WINDOW)),
                _ => Err(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: "token response without a name".into() }),
            }
        })
    }
}

/// Used when no key is configured, so the failure surfaces as a normal dictation error.
pub struct MissingKey;

impl TokenSource for MissingKey {
    fn mint(&self) -> TokenFuture {
        Box::pin(async {
            Err(SttFailure { code: ErrorCode::AuthExpired, try_fallback: false, detail: "GEMINI_API_KEY is not in the local .env".into() })
        })
    }
}

/// Holds one ready token and tops itself up in the background.
pub struct TokenPool {
    source: Arc<dyn TokenSource>,
    ready: Mutex<Option<Token>>,
    refilling: AtomicBool,
    runtime: Handle,
}

impl TokenPool {
    pub fn new(source: Arc<dyn TokenSource>, runtime: Handle) -> Arc<Self> {
        let pool = Arc::new(Self { source, ready: Mutex::new(None), refilling: AtomicBool::new(false), runtime: runtime.clone() });
        let weak: Weak<Self> = Arc::downgrade(&pool);
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(REFRESH_EVERY).await;
                let Some(pool) = weak.upgrade() else { return };
                pool.renew_if_aging();
            }
        });
        pool
    }

    /// Makes sure a usable token will be ready for the next dictation.
    pub fn refill(self: &Arc<Self>) {
        let has_fresh = self.ready.lock().unwrap().as_ref().is_some_and(Token::is_fresh);
        if !has_fresh {
            self.mint_ahead();
        }
    }

    /// Replaces a token that would run out before the next check, so that a dictation after a
    /// long quiet spell still finds one ready. The old one stays until the new one arrives.
    /// With no token ready nobody has asked for one: whoever dictates through Clarion needs none.
    fn renew_if_aging(self: &Arc<Self>) {
        let aging = self.ready.lock().unwrap().as_ref().is_some_and(|token| !token.outlasts_next_check());
        if aging {
            self.mint_ahead();
        }
    }

    fn mint_ahead(self: &Arc<Self>) {
        if self.refilling.swap(true, Ordering::SeqCst) {
            return;
        }
        let pool = self.clone();
        self.runtime.spawn(async move {
            let minted = pool.source.mint().await;
            match minted {
                Ok(token) => *pool.ready.lock().unwrap() = Some(token),
                // Not fatal: the next dictation mints its own and reports any real problem.
                Err(failure) => log::warn!("token refill failed: {} ({})", failure.code.as_str(), failure.detail),
            }
            pool.refilling.store(false, Ordering::SeqCst);
        });
    }

    /// After signing out, a token minted for that account must not start another dictation.
    pub fn discard(&self) {
        *self.ready.lock().unwrap() = None;
    }

    /// Hands over a token, minting one on the spot if none is ready. Tokens are single use.
    pub async fn take(self: &Arc<Self>) -> Result<Token, SttFailure> {
        let ready = self.ready.lock().unwrap().take().filter(Token::is_fresh);
        let token = match ready {
            Some(token) => token,
            None => self.source.mint().await?,
        };
        self.refill();
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    struct Counting(Arc<AtomicU32>);

    impl TokenSource for Counting {
        fn mint(&self) -> TokenFuture {
            let number = self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Token::new(format!("auth_tokens/{number}"), Duration::from_secs(600))) })
        }
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    #[tokio::test]
    async fn a_token_is_ready_ahead_of_time_and_replaced_after_use() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted.clone())), Handle::current());
        pool.refill();
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 1);

        let first = pool.take().await.unwrap();
        assert_eq!(first.value(), "auth_tokens/0", "no new mint was needed");
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 2, "the next one is on its way");

        assert_eq!(pool.take().await.unwrap().value(), "auth_tokens/1", "tokens are never reused");
    }

    #[tokio::test]
    async fn without_a_ready_token_one_is_minted_on_the_spot() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted)), Handle::current());
        assert_eq!(pool.take().await.unwrap().value(), "auth_tokens/0");
    }

    #[tokio::test]
    async fn a_stale_token_is_not_handed_out() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted)), Handle::current());
        *pool.ready.lock().unwrap() = Some(Token::new("auth_tokens/old".into(), Duration::from_secs(5)));
        assert_eq!(pool.take().await.unwrap().value(), "auth_tokens/0");
    }

    #[tokio::test]
    async fn a_token_that_would_run_out_before_the_next_check_is_replaced_in_time() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted.clone())), Handle::current());

        *pool.ready.lock().unwrap() = Some(Token::new("auth_tokens/long".into(), REFRESH_EVERY * 2));
        pool.renew_if_aging();
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 0, "plenty of life left");

        // Still usable now, so a plain refill would leave it, and it would die before the next look.
        *pool.ready.lock().unwrap() = Some(Token::new("auth_tokens/aging".into(), REFRESH_EVERY / 2));
        pool.refill();
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 0);
        pool.renew_if_aging();
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 1);
        assert_eq!(pool.take().await.unwrap().value(), "auth_tokens/0", "the new one replaced it");
    }

    #[tokio::test]
    async fn no_token_is_minted_until_someone_wants_one() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted.clone())), Handle::current());
        pool.renew_if_aging();
        settle().await;
        assert_eq!(minted.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_refresh_period_is_shorter_than_a_tokens_life() {
        assert!(REFRESH_EVERY + SAFETY_MARGIN < NEW_SESSION_WINDOW);
    }

    #[tokio::test]
    async fn a_discarded_token_is_not_handed_out() {
        let minted = Arc::new(AtomicU32::new(0));
        let pool = TokenPool::new(Arc::new(Counting(minted)), Handle::current());
        pool.refill();
        settle().await;
        pool.discard();
        assert_eq!(pool.take().await.unwrap().value(), "auth_tokens/1", "a new one was minted instead");
    }

    #[tokio::test]
    async fn a_missing_key_reports_a_clear_failure() {
        let pool = TokenPool::new(Arc::new(MissingKey), Handle::current());
        let failure = pool.take().await.unwrap_err();
        assert_eq!(failure.code, ErrorCode::AuthExpired);
        assert!(!failure.try_fallback);
    }

    #[test]
    fn tokens_do_not_show_up_in_debug_output() {
        let token = Token::new("auth_tokens/secret".into(), Duration::from_secs(1));
        assert!(!format!("{token:?}").contains("secret"));
    }

    #[test]
    fn http_statuses_map_to_what_the_user_can_act_on() {
        assert_eq!(http_failure(401, String::new()).code, ErrorCode::AuthExpired);
        assert_eq!(http_failure(403, String::new()).code, ErrorCode::AuthExpired);
        assert_eq!(http_failure(429, String::new()).code, ErrorCode::QuotaExceeded);
        let server_error = http_failure(503, String::new());
        assert_eq!(server_error.code, ErrorCode::SttFailed);
        assert!(server_error.try_fallback);
    }
}
