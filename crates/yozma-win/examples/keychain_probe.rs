//! What one build of Yozma can read of another's in a Mac's keychain (apps/desktop/e2e/mac-keychain.sh).
//! Only for a machine nobody uses: it writes to the real keychain.

#[cfg(target_os = "macos")]
fn main() {
    use security_framework::os::macos::keychain::SecKeychain;
    use yozma_win::credentials::{Credential, hand_over, take_back};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // Unless a window is what is being tried, what would bring one up is a refusal.
    let _quiet = std::env::var_os("ASK").is_none().then(|| SecKeychain::disable_user_interaction().unwrap());
    let show = |name: &str| {
        let credential = Credential::new(name);
        match credential.read() {
            Some(secret) => println!("{secret}"),
            None if credential.refused() => println!("refused"),
            None => println!("absent"),
        }
    };
    match args[..] {
        ["read", name] => show(name),
        // As the app does: the sign-in is looked at again and again.
        ["read-often", name] => (0..5).for_each(|_| show(name)),
        ["write", name, secret] => Credential::new(name).write(secret).unwrap(),
        ["delete", name] => Credential::new(name).delete(),
        ["hand-over", name] => {
            show(name);
            hand_over();
        }
        ["hand-over-then-write", name, secret] => {
            show(name);
            hand_over();
            Credential::new(name).write(secret).unwrap();
        }
        ["hand-over-then-back", name] => {
            show(name);
            hand_over();
            take_back();
        }
        _ => panic!("read, read-often, write, delete, hand-over, hand-over-then-write or hand-over-then-back"),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("only on a Mac");
}
