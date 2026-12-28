//! Secrets in the desktop's own keyring (GNOME Keyring, KWallet), through the Secret Service.
//!
//! A bare window manager may run none. Then they are kept in a file only this person can read, as
//! command-line programs do: without a place for them there is no sign-in and no history at all.

use super::session::{PlatformError, failed};
use super::system::data_home;
use crate::remembered::{Found, Remembered};
use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const DEFAULT_COLLECTION: &str = "/org/freedesktop/secrets/aliases/default";
/// The person may have to type the keyring's password, or find it first.
const UNLOCK_PATIENCE: Duration = Duration::from_secs(90);
const STAYED_LOCKED: &str = "it stayed locked";

/// An unlocked keyring stays so, but one the person would not unlock asks again at every look.
static KNOWN: Remembered = Remembered::new();

/// The session it was handed over in, how it is sealed (it is not, on this person's own bus), the
/// secret and what it is.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

pub struct Credential {
    name: String,
}

struct Keyring {
    bus: Connection,
    session: OwnedObjectPath,
}

impl Keyring {
    fn open() -> zbus::Result<Self> {
        let bus = Connection::session()?;
        let answer = bus.call_method(
            Some(SERVICE),
            SERVICE_PATH,
            Some("org.freedesktop.Secret.Service"),
            "OpenSession",
            &("plain", Value::from("")),
        )?;
        let (_, session): (OwnedValue, OwnedObjectPath) = answer.body().deserialize()?;
        Ok(Self { bus, session })
    }

    fn service(&self) -> zbus::Result<Proxy<'_>> {
        Proxy::new(&self.bus, SERVICE, SERVICE_PATH, "org.freedesktop.Secret.Service")
    }

    /// Shows the person whatever the keyring wants to ask, if anything, and waits for the answer.
    fn ask(&self, prompt: &OwnedObjectPath) -> zbus::Result<()> {
        if prompt.as_str() == "/" {
            return Ok(());
        }
        let proxy = Proxy::new(&self.bus, SERVICE, prompt.as_str(), "org.freedesktop.Secret.Prompt")?;
        proxy.call_method("Prompt", &(""))?;
        Ok(())
    }

    /// The items kept under this name, unlocked.
    fn items(&self, name: &str) -> zbus::Result<Vec<OwnedObjectPath>> {
        let service = self.service()?;
        let search = || service.call::<_, _, (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)>("SearchItems", &(attributes(name),));
        let (open, locked) = search()?;
        if !open.is_empty() || locked.is_empty() {
            return Ok(open);
        }
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(locked,))?;
        self.ask(&prompt)?;
        let asked = Instant::now();
        loop {
            let (open, _) = search()?;
            if !open.is_empty() {
                return Ok(open);
            }
            if asked.elapsed() > UNLOCK_PATIENCE {
                return Err(zbus::Error::Failure(STAYED_LOCKED.to_string()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn read(&self, name: &str) -> zbus::Result<Option<String>> {
        let Some(item) = self.items(name)?.into_iter().next() else { return Ok(None) };
        let item = Proxy::new(&self.bus, SERVICE, item, "org.freedesktop.Secret.Item")?;
        let ((_, _, secret, _),): (Secret,) = item.call("GetSecret", &(&self.session,))?;
        Ok(String::from_utf8(secret).ok())
    }

    fn write(&self, name: &str, secret: &str) -> zbus::Result<()> {
        let service = self.service()?;
        let collection = OwnedObjectPath::try_from(DEFAULT_COLLECTION)?;
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(vec![&collection],))?;
        self.ask(&prompt)?;
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(format!("Yozma ({name})"))),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes(name))),
        ]);
        let secret = (&self.session, Vec::<u8>::new(), secret.as_bytes(), "text/plain; charset=utf8");
        let collection = Proxy::new(&self.bus, SERVICE, collection, "org.freedesktop.Secret.Collection")?;
        let asked = Instant::now();
        loop {
            match collection.call::<_, _, (OwnedObjectPath, OwnedObjectPath)>("CreateItem", &(&properties, &secret, true)) {
                Ok((_, prompt)) => return self.ask(&prompt),
                // The person is still typing the keyring's password.
                Err(zbus::Error::MethodError(name, _, _))
                    if name.as_str() == "org.freedesktop.Secret.Error.IsLocked" && asked.elapsed() < UNLOCK_PATIENCE =>
                {
                    std::thread::sleep(Duration::from_millis(300));
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn delete(&self, name: &str) -> zbus::Result<()> {
        for item in self.items(name)? {
            let prompt: OwnedObjectPath = Proxy::new(&self.bus, SERVICE, item, "org.freedesktop.Secret.Item")?.call("Delete", &())?;
            self.ask(&prompt)?;
        }
        Ok(())
    }
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", "app.yozma.desktop"), ("name", name)])
}

impl Credential {
    pub fn new(target: &str) -> Self {
        Self { name: target.to_string() }
    }

    fn file(&self) -> PathBuf {
        let safe: String = self.name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' }).collect();
        data_home().join("Yozma").join("keys").join(safe)
    }

    pub fn read(&self) -> Option<String> {
        KNOWN.look(&self.name, || self.ask()).secret()
    }

    /// Whether it is there and was not given. Whoever would make a new one must not then.
    pub fn refused(&self) -> bool {
        KNOWN.look(&self.name, || self.ask()) == Found::Refused
    }

    fn ask(&self) -> Found {
        let mut nothing = Found::Absent;
        match Keyring::open().and_then(|keyring| keyring.read(&self.name)) {
            Ok(Some(secret)) => return Found::Secret(secret),
            Ok(None) => {}
            Err(error) => {
                log::warn!("the keyring does not answer: {error}");
                if matches!(&error, zbus::Error::Failure(why) if why == STAYED_LOCKED) {
                    nothing = Found::Refused;
                }
            }
        }
        std::fs::read_to_string(self.file()).map_or(nothing, Found::Secret)
    }

    pub fn write(&self, secret: &str) -> Result<(), PlatformError> {
        let mut known = KNOWN.lock();
        self.keep(secret)?;
        known.insert(self.name.clone(), Found::Secret(secret.to_string()));
        Ok(())
    }

    fn keep(&self, secret: &str) -> Result<(), PlatformError> {
        match Keyring::open().and_then(|keyring| keyring.write(&self.name, secret)) {
            Ok(()) => {
                let _ = std::fs::remove_file(self.file());
                Ok(())
            }
            Err(error) => {
                log::warn!("no keyring to keep a secret in, a file of this person's own does: {error}");
                self.write_file(secret)
            }
        }
    }

    fn write_file(&self, secret: &str) -> Result<(), PlatformError> {
        let file = self.file();
        if let Some(folder) = file.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(failed)?;
        }
        // Written anew beside it, so that it is never there half, nor readable by others for a moment.
        let fresh = file.with_extension("new");
        let _ = std::fs::remove_file(&fresh);
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&fresh).map_err(failed)?;
        out.write_all(secret.as_bytes()).and_then(|()| out.sync_all()).map_err(failed)?;
        std::fs::rename(&fresh, &file).map_err(failed)
    }

    /// Gone afterwards, whether or not it was there before.
    pub fn delete(&self) {
        let mut known = KNOWN.lock();
        known.insert(self.name.clone(), Found::Absent);
        let _ = std::fs::remove_file(self.file());
        if let Err(error) = Keyring::open().and_then(|keyring| keyring.delete(&self.name)) {
            log::warn!("the keyring does not answer: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn without_a_keyring_only_this_person_can_read_the_file() {
        let credential = Credential::new(&format!("Yozma/test-file-{}", std::process::id()));
        credential.write_file("birinchi").unwrap();
        credential.write_file("ikkinchi, ўзбекча").unwrap();
        let file = credential.file();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ikkinchi, ўзбекча");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(file).unwrap();
    }

    /// With a keyring or without: `YOZMA_TEST_DESKTOP=1`.
    #[test]
    fn a_secret_is_written_read_and_deleted() {
        if std::env::var_os("YOZMA_TEST_DESKTOP").is_none() {
            return;
        }
        let credential = Credential::new(&format!("Yozma/test-round-trip-{}", std::process::id()));
        credential.delete();
        assert_eq!(credential.read(), None);
        credential.write("birinchi").unwrap();
        credential.write("ikkinchi, ўзбекча").unwrap();
        // As the next start would: nothing is remembered from this one.
        KNOWN.lock().clear();
        assert_eq!(credential.read().as_deref(), Some("ikkinchi, ўзбекча"), "writing again replaces it");
        credential.delete();
        KNOWN.lock().clear();
        assert_eq!(credential.read(), None);
    }
}
