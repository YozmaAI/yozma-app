//! Says whether macOS lets this program type (apps/desktop/e2e/mac-permission.sh). Asks nothing.

#[cfg(target_os = "macos")]
fn main() {
    println!("{:?}", yozma_win::system::typing());
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("only on a Mac");
}
