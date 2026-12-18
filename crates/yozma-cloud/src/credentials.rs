use std::sync::Mutex;

/// Where the refresh token lives between runs. On Windows that is Credential Manager. The access
/// token is never stored: it lasts minutes and a new one is a request away.
pub trait CredentialStore: Send + Sync + 'static {
    fn load(&self) -> Option<String>;
    fn save(&self, secret: &str);
    fn clear(&self);
}

/// For tests and headless runs, which must not touch the real sign-in of whoever runs them.
#[derive(Default)]
pub struct MemoryCredentials(Mutex<Option<String>>);

impl CredentialStore for MemoryCredentials {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }

    fn save(&self, secret: &str) {
        *self.0.lock().unwrap() = Some(secret.to_string());
    }

    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}
