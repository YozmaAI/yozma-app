//! Which programs have a microphone open. Only Kotib asks, and it is not on Linux yet.

use super::session::PlatformError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicUser {
    /// The program's name in lower case.
    pub id: String,
    /// As the person knows it, such as "Google Chrome".
    pub name: String,
}

pub struct MicUse(());

impl MicUse {
    pub fn new() -> Result<Self, PlatformError> {
        Err(PlatformError("not on Linux yet".into()))
    }

    pub fn now(&self) -> Result<Vec<MicUser>, PlatformError> {
        Ok(Vec::new())
    }
}
