//! Waits for a sign-in link the way the running app does, with no hook, bar, microphone or
//! window, so nothing on the desktop is touched. Prints the address to open and then the result.
//! `tools/dictation-test/deep-link-probe.ps1` plays the browser's part.
//!
//!     login_probe <backend url> <data dir> [seconds]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yozma_app::{CredentialChoice, LoginCheck, Provider, probe_cloud_link};
use yozma_core::Locale;

fn describe_check(check: LoginCheck) -> String {
    match check {
        LoginCheck::Verified(account) => format!("verified as {:?}", account.display_name),
        other => format!("{other:?}"),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().expect("usage: login_probe <url> <data dir> [seconds]");
    let data_dir = args.next().expect("usage: login_probe <url> <data dir> [seconds]");
    let seconds: u64 = args.next().map_or(30, |value| value.parse().expect("seconds"));

    let (link, runtime) = probe_cloud_link(&url, Path::new(&data_dir), CredentialChoice::Memory);
    let link = Arc::new(link);
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = finished.clone();
    link.on_login_finished(move || flag.store(true, std::sync::atomic::Ordering::SeqCst));

    println!("OPEN {}", link.login_address(Provider::Google, Locale::UzLatin));

    let started = Instant::now();
    while !finished.load(std::sync::atomic::Ordering::SeqCst) && started.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("finished: {}", finished.load(std::sync::atomic::Ordering::SeqCst));
    println!("signed in: {}", link.is_signed_in());
    println!("problem: {:?}", link.login_problem());
    if link.is_signed_in() {
        let probe = link.clone();
        match runtime.block_on(async move { probe.account().await }) {
            Ok(account) => println!("account: {:?}, plan {}", account.display_name, account.plan),
            Err(error) => println!("account failed: {error}"),
        }
        let probe = link.clone();
        println!("check: {}", runtime.block_on(async move { describe_check(probe.check_login().await) }));
    }
    // A token the backend has never seen, as one kept in Windows can turn out to be.
    println!("check with a dead token: {}", runtime.block_on(async move { describe_check(link.check_login_with("no-such-token").await) }));
}
