//! Answers AI assistants from a database as the running app does, without its window, microphone or keys, to try
//! `--mcp` with a real one. The database's own setting says whether they may read. Prints what `--signal` passes
//! on. Until a line is typed.
//!
//!     assistants_host <data dir>

use std::path::Path;
use yozma_app::{CredentialChoice, assistants, open_store};

fn main() {
    let data_dir = std::env::args().nth(1).expect("usage: assistants_host <data dir>");
    let store = open_store(Path::new(&data_dir), CredentialChoice::System).expect("the database");
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    assistants::listen(runtime.handle(), store, |signal| println!("{:?} {}", signal.event, signal.turn));
    println!("ready");
    let _ = std::io::stdin().read_line(&mut String::new());
}
