//! Secrets in the login keychain.
//!
//! Yozma is signed without a certificate, so to macOS every build is another program, and the keychain
//! asks for the person's password before it gives one build what another build kept. The window's
//! "Allow" is good for one read only. So each secret is read once in a run, one that had to be asked
//! for is kept anew as this build's own, and a build that is about to be replaced by an update hands
//! its secrets to the next one (`hand_over`), which then has nothing to ask.

use crate::mac_ffi::PlatformError;
use crate::remembered::{Found, Remembered};
use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Reference, SearchResult};
use security_framework::os::macos::keychain::SecKeychain;
use security_framework::passwords::{get_generic_password, set_generic_password};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const SERVICE: &str = "Yozma";
/// errSecItemNotFound
const NOT_THERE: i32 = -25300;

static KNOWN: Remembered = Remembered::new();
/// What the build before this one left is looked for once.
static TAKEN: AtomicBool = AtomicBool::new(false);
/// An update is being installed: whatever changes now has to reach the next build too.
static HANDED_OVER: AtomicBool = AtomicBool::new(false);

pub struct Credential {
    account: String,
}

impl Credential {
    pub fn new(target: &str) -> Self {
        Self { account: target.to_string() }
    }

    pub fn read(&self) -> Option<String> {
        self.look().secret()
    }

    /// Whether it is there and was not given. Whoever would make a new one must not then.
    pub fn refused(&self) -> bool {
        self.look() == Found::Refused
    }

    fn look(&self) -> Found {
        take_over();
        KNOWN.look(&self.account, || ask(&self.account))
    }

    pub fn write(&self, secret: &str) -> Result<(), PlatformError> {
        take_over();
        let mut known = KNOWN.lock();
        // What this build has read or written is its own by now, and is changed in place.
        let own = matches!(known.get(&self.account), Some(Found::Secret(_)));
        if !(own && without_asking(|| set_generic_password(SERVICE, &self.account, secret.as_bytes())).is_ok()) {
            keep_as_own(&self.account, secret).map_err(|error| PlatformError(error.to_string()))?;
        }
        known.insert(self.account.clone(), Found::Secret(secret.to_string()));
        hand_over_again(&known);
        Ok(())
    }

    /// Gone afterwards, whether or not it was there before.
    pub fn delete(&self) {
        take_over();
        let mut known = KNOWN.lock();
        delete_whoever_made_it(&self.account);
        known.insert(self.account.clone(), Found::Absent);
        hand_over_again(&known);
    }
}

/// Runs it with no window coming up: what would have needed one fails instead.
fn without_asking<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    // Already off in a test run, and then it has to stay off.
    let _quiet = if SecKeychain::user_interaction_allowed()? { Some(SecKeychain::disable_user_interaction()?) } else { None };
    work()
}

fn ask(account: &str) -> Found {
    let found = |bytes: Vec<u8>| String::from_utf8(bytes).map_or(Found::Absent, Found::Secret);
    match without_asking(|| get_generic_password(SERVICE, account)) {
        Ok(bytes) => return found(bytes),
        Err(error) if error.code() == NOT_THERE => return Found::Absent,
        // Another build's, or the keychain is locked. Now the person is asked.
        Err(error) => log::info!("the keychain has to ask before it gives {account}: {error}"),
    }
    match get_generic_password(SERVICE, account) {
        Ok(bytes) => {
            let found = found(bytes);
            if let Found::Secret(secret) = &found {
                make_own(account, secret);
            }
            found
        }
        Err(error) if error.code() == NOT_THERE => Found::Absent,
        Err(error) => {
            log::warn!("the keychain did not give {account}: {error}");
            Found::Refused
        }
    }
}

/// An item belongs to the program that made it, and stays that one's when another writes into it: that
/// asks nothing, but whoever wrote could not read it back. So it is made again.
fn keep_as_own(account: &str, secret: &str) -> Result<(), Error> {
    delete_whoever_made_it(account);
    set_generic_password(SERVICE, account, secret.as_bytes())
}

/// Asks nothing. `SecItemDelete` refuses another build's item (errSecInvalidOwnerEdit), so the item
/// itself is found and deleted, as the system's own `security` does.
fn delete_whoever_made_it(account: &str) {
    let mut search = ItemSearchOptions::new();
    search.class(ItemClass::generic_password()).service(SERVICE).account(account).load_refs(true);
    for found in search.search().unwrap_or_default() {
        if let SearchResult::Ref(Reference::KeychainItem(item)) = found {
            item.delete();
        }
    }
}

/// The person said yes once, and is not asked again by this build. For the moment between the old item
/// and the new one the secret is in a file, or a crash there would cost the person their history.
fn make_own(account: &str, secret: &str) {
    let file = being_made_own_file();
    let only = BTreeMap::from([(account.to_string(), Found::Secret(secret.to_string()))]);
    if let Err(error) = write_file(&file, &only) {
        log::warn!("{account} stays another build's, and will be asked for again: {error}");
        return;
    }
    match keep_as_own(account, secret) {
        Ok(()) => remove(&file),
        Err(error) => log::error!("could not keep {account} anew, the next start tries again: {error}"),
    }
}

/// Just before an update is installed: what this build may read, for the next one to keep as its own.
/// Only this person can read the file, and the next start removes it.
pub fn hand_over() {
    let known = KNOWN.lock();
    match write_file(&handed_over_file(), &known) {
        Ok(()) => HANDED_OVER.store(true, Ordering::SeqCst),
        Err(error) => log::warn!("the next version will have to ask for the keychain: {error}"),
    }
}

/// There was no update after all.
pub fn take_back() {
    let _known = KNOWN.lock();
    if HANDED_OVER.swap(false, Ordering::SeqCst) {
        remove(&handed_over_file());
    }
}

fn hand_over_again(known: &BTreeMap<String, Found>) {
    if HANDED_OVER.load(Ordering::SeqCst)
        && let Err(error) = write_file(&handed_over_file(), known)
    {
        // An old sign-in is worse than none: it would end the new version's.
        log::warn!("the next version will have to ask for the keychain: {error}");
        remove(&handed_over_file());
    }
}

/// What the build before this one left, and what a crash left half done, kept as this build's own.
fn take_over() {
    if TAKEN.load(Ordering::SeqCst) {
        return;
    }
    let mut known = KNOWN.lock();
    if TAKEN.swap(true, Ordering::SeqCst) {
        return;
    }
    for file in [being_made_own_file(), handed_over_file()] {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let mut all_kept = true;
        for (account, secret) in text.lines().filter_map(|line| line.split_once('\t')) {
            if let Err(error) = keep_as_own(account, secret) {
                log::error!("could not keep {account} from the version before: {error}");
                all_kept = false;
            }
            known.insert(account.to_string(), Found::Secret(secret.to_string()));
        }
        // One that could not be kept is nowhere else, so the file stays for the next start.
        if all_kept {
            remove(&file);
        }
    }
}

fn handed_over_file() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join("Library/Application Support/Yozma/for-the-next-version")
}

fn being_made_own_file() -> PathBuf {
    handed_over_file().with_file_name("being-kept-anew")
}

fn write_file(file: &Path, known: &BTreeMap<String, Found>) -> std::io::Result<()> {
    let mut lines = String::new();
    for (account, found) in known {
        if let Found::Secret(secret) = found
            && !secret.contains(['\n', '\t'])
        {
            lines.push_str(&format!("{account}\t{secret}\n"));
        }
    }
    if let Some(folder) = file.parent() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    }
    // Written anew beside it, so that it is never there half, nor readable by others for a moment.
    let fresh = file.with_extension("new");
    remove(&fresh);
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&fresh)?;
    out.write_all(lines.as_bytes())?;
    out.sync_all()?;
    std::fs::rename(&fresh, file)
}

fn remove(file: &Path) {
    let _ = std::fs::remove_file(file);
}
