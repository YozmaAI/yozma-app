//! Signing in through the browser. The password never touches the app: the person signs in on
//! the provider's own page, and a one-time code comes back over the `yozma://` link. Any program
//! could claim that scheme, so the code alone is useless without the verifier held here (PKCE),
//! and a link for a login this app did not start is ignored.

use crate::client::{Cloud, CloudError, ErrorKind, TokenPair, parse};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use yozma_core::Locale;

/// As long as the backend keeps its side of the login.
const LOGIN_WINDOW: Duration = Duration::from_secs(10 * 60);
const DEEP_LINK_PREFIX: &str = "yozma://auth/callback?";
#[cfg(windows)]
const PLATFORM: &str = "windows";
#[cfg(target_os = "android")]
const PLATFORM: &str = "android";
#[cfg(target_os = "linux")]
const PLATFORM: &str = "linux";
#[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
const PLATFORM: &str = "macos";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Google,
    Telegram,
}

impl Provider {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "google" => Some(Self::Google),
            "telegram" => Some(Self::Telegram),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Telegram => "telegram",
        }
    }
}

/// Deliberately no `Debug`: the verifier must not reach a log.
pub(crate) struct PendingLogin {
    verifier: String,
    state: String,
    /// Wall-clock milliseconds rather than an `Instant`, so a phone can keep the login across
    /// the app being ended while the browser is open.
    started_ms: u64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or(0)
}

impl PendingLogin {
    fn expired(&self) -> bool {
        // A clock set backwards counts as expired too: better a new login than an endless one.
        let now = now_ms();
        now < self.started_ms || Duration::from_millis(now - self.started_ms) > LOGIN_WINDOW
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginProblem {
    /// Not a link for the login in progress, so it is ignored and that login stays open.
    NotOurs,
    Cancelled,
    Failed(CloudError),
}

impl std::fmt::Display for LoginProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOurs => write!(f, "a sign-in link for no login in progress"),
            Self::Cancelled => write!(f, "sign-in was cancelled"),
            Self::Failed(error) => write!(f, "sign-in failed: {error}"),
        }
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has no randomness to give");
    URL_SAFE_NO_PAD.encode(bytes)
}

fn s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

impl Cloud {
    /// Starts a login and returns the address to open in the browser. Starting another one
    /// replaces it, so only the most recent attempt can finish.
    pub fn begin_login(&self, provider: Provider, locale: Locale) -> String {
        let verifier = random_token();
        let state = random_token();
        let mut url = url::Url::parse(&self.url(&format!("/v1/auth/{}/start", provider.as_str()))).expect("the base was checked");
        url.query_pairs_mut()
            .append_pair("code_challenge", &s256(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("locale", locale.as_str());
        if self.skip_site_session.load(Ordering::Relaxed) {
            url.query_pairs_mut().append_pair("fresh", "1");
        }
        *self.pending_login.lock().unwrap() = Some(PendingLogin { verifier, state, started_ms: now_ms() });
        url.into()
    }

    /// Finishes a login with the link the browser handed over.
    pub async fn complete_login(&self, link: &str) -> Result<(), LoginProblem> {
        let query = link.strip_prefix(DEEP_LINK_PREFIX).ok_or(LoginProblem::NotOurs)?;
        let value_of =
            |name: &str| url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        let state = value_of("state").ok_or(LoginProblem::NotOurs)?;

        // Taken out only once the link is known to be for this login, so a stray link cannot
        // end the one the person is in the middle of.
        let verifier = {
            let mut pending = self.pending_login.lock().unwrap();
            let current = pending.as_ref().filter(|login| login.state == state).ok_or(LoginProblem::NotOurs)?;
            let expired = current.expired();
            let verifier = current.verifier.clone();
            *pending = None;
            if expired {
                return Err(LoginProblem::NotOurs);
            }
            verifier
        };

        if let Some(error) = value_of("error") {
            return Err(if error == "cancelled" {
                LoginProblem::Cancelled
            } else {
                LoginProblem::Failed(CloudError::new(ErrorKind::Server, "the provider refused"))
            });
        }
        let code = value_of("code").ok_or(LoginProblem::NotOurs)?;
        let body = serde_json::json!({
            "code": code,
            "codeVerifier": verifier,
            "platform": PLATFORM,
            "appVersion": self.config.app_version,
        })
        .to_string();
        let bytes = self.unauthenticated_post("/v1/auth/exchange", body).await.map_err(LoginProblem::Failed)?;
        let pair: TokenPair = parse(&bytes).map_err(LoginProblem::Failed)?;
        self.store_tokens(pair).await;
        self.skip_site_session.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// The login in progress as one line, for a phone to keep while the browser is open: Android
    /// may end the app before the person comes back, and the link would then find no login.
    /// It holds the verifier, so it belongs in app-private storage and nowhere else.
    pub fn pending_login_snapshot(&self) -> Option<String> {
        let pending = self.pending_login.lock().unwrap();
        let login = pending.as_ref().filter(|login| !login.expired())?;
        Some(format!("{}.{}.{}", login.state, login.verifier, login.started_ms))
    }

    /// Brings back a login kept with [`Self::pending_login_snapshot`]. A login already in memory
    /// wins, and an expired or malformed one is refused.
    pub fn restore_pending_login(&self, snapshot: &str) -> bool {
        let mut parts = snapshot.split('.');
        let (Some(state), Some(verifier), Some(started), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        let Ok(started_ms) = started.parse::<u64>() else {
            return false;
        };
        let login = PendingLogin { verifier: verifier.to_string(), state: state.to_string(), started_ms };
        if state.is_empty() || verifier.is_empty() || login.expired() {
            return false;
        }
        let mut pending = self.pending_login.lock().unwrap();
        if pending.is_some() {
            return false;
        }
        *pending = Some(login);
        true
    }

    /// For tests against a backend in fake mode: walks the browser's part without a browser.
    /// A real backend ignores `fake_user` and answers with the provider's page, so this fails.
    pub async fn sign_in_fake(&self, provider: Provider, person: &str) -> Result<(), LoginProblem> {
        let start = format!("{}&fake_user={person}", self.begin_login(provider, Locale::default()));
        let page = async {
            let response = self.http.get(&start).send().await?;
            response.text().await
        }
        .await
        .map_err(|_| LoginProblem::Failed(CloudError::new(ErrorKind::Offline, "the backend did not answer")))?;
        let begins = page.find("yozma://").ok_or(LoginProblem::NotOurs)?;
        let rest = &page[begins..];
        let link = rest[..rest.find('"').ok_or(LoginProblem::NotOurs)?].replace("&amp;", "&");
        self.complete_login(&link).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_follows_rfc_7636() {
        // The test vector from the RFC's appendix.
        assert_eq!(s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    fn cloud() -> std::sync::Arc<Cloud> {
        let config = crate::CloudConfig { base_url: "http://127.0.0.1:9".into(), app_version: "test".into() };
        Cloud::new(config, std::sync::Arc::new(crate::MemoryCredentials::default())).unwrap()
    }

    #[test]
    fn a_login_survives_the_app_being_ended() {
        let before = cloud();
        assert_eq!(before.pending_login_snapshot(), None);
        before.begin_login(Provider::Google, Locale::default());
        let kept = before.pending_login_snapshot().unwrap();

        let after = cloud();
        assert!(after.restore_pending_login(&kept));
        assert_eq!(after.pending_login_snapshot().as_deref(), Some(kept.as_str()));
        // The one already in memory wins.
        assert!(!after.restore_pending_login(&kept));
    }

    #[tokio::test]
    async fn after_signing_out_the_browser_session_is_skipped() {
        let cloud = cloud();
        assert!(!cloud.begin_login(Provider::Google, Locale::default()).contains("fresh="));
        cloud.sign_out().await;
        assert!(cloud.begin_login(Provider::Google, Locale::default()).contains("&fresh=1"));
    }

    #[test]
    fn a_stale_or_broken_snapshot_is_refused() {
        let fresh = cloud();
        assert!(!fresh.restore_pending_login("state.verifier.0"));
        let in_future = now_ms() + 60_000;
        assert!(!fresh.restore_pending_login(&format!("state.verifier.{in_future}")));
        assert!(!fresh.restore_pending_login("state.verifier"));
        assert!(!fresh.restore_pending_login("state.verifier.12.extra"));
        assert!(!fresh.restore_pending_login(&format!(".verifier.{}", now_ms())));
        assert!(fresh.restore_pending_login(&format!("state.verifier.{}", now_ms())));
    }

    #[test]
    fn tokens_are_long_enough_and_url_safe() {
        let token = random_token();
        assert_eq!(token.len(), 43);
        assert!(token.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'));
        assert_ne!(token, random_token());
    }
}
