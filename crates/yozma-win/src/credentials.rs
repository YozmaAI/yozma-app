//! One secret in Windows Credential Manager: encrypted for this Windows user, on this machine.

use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR};

pub struct Credential {
    target: HSTRING,
}

impl Credential {
    pub fn new(target: &str) -> Self {
        Self { target: HSTRING::from(target) }
    }

    pub fn read(&self) -> Option<String> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe { CredReadW(&self.target, CRED_TYPE_GENERIC, None, &mut found) }.ok()?;
        // SAFETY: on success `found` points to a credential owned by the system until `CredFree`,
        // and the blob pointer and size in it describe valid memory.
        unsafe {
            let credential = &*found;
            let blob = std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize);
            let value = String::from_utf8(blob.to_vec()).ok();
            CredFree(found as *const _);
            value
        }
    }

    pub fn write(&self, secret: &str) -> windows::core::Result<()> {
        let mut blob = secret.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(self.target.as_ptr() as *mut u16),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        let written = unsafe { CredWriteW(&credential, 0) };
        blob.fill(0);
        written
    }

    /// Gone afterwards, whether or not it was there before.
    pub fn delete(&self) {
        let _ = unsafe { CredDeleteW(&self.target, CRED_TYPE_GENERIC, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its own name, holding a value made up here: the real sign-in entry is never touched.
    fn scratch(name: &str) -> Credential {
        Credential::new(&format!("Yozma/test-{name}-{}", std::process::id()))
    }

    #[test]
    fn a_secret_is_written_read_and_deleted() {
        let credential = scratch("round-trip");
        credential.delete();
        assert_eq!(credential.read(), None);

        credential.write("birinchi").unwrap();
        assert_eq!(credential.read().as_deref(), Some("birinchi"));

        credential.write("ikkinchi, ўзбекча").unwrap();
        assert_eq!(credential.read().as_deref(), Some("ikkinchi, ўзбекча"), "writing again replaces it");

        credential.delete();
        assert_eq!(credential.read(), None);
        credential.delete();
    }
}
