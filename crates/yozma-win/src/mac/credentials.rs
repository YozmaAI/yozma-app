//! Secrets in the login keychain.

use crate::mac_ffi::PlatformError;
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

const SERVICE: &str = "Yozma";

pub struct Credential {
    account: String,
}

impl Credential {
    pub fn new(target: &str) -> Self {
        Self { account: target.to_string() }
    }

    pub fn read(&self) -> Option<String> {
        let bytes = get_generic_password(SERVICE, &self.account).ok()?;
        String::from_utf8(bytes).ok()
    }

    pub fn write(&self, secret: &str) -> Result<(), PlatformError> {
        set_generic_password(SERVICE, &self.account, secret.as_bytes()).map_err(|error| PlatformError(error.to_string()))
    }

    pub fn delete(&self) {
        let _ = delete_generic_password(SERVICE, &self.account);
    }
}
