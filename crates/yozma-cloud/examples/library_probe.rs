//! Two devices of one person against a running backend in fake sign-in mode: what one writes, the
//! other gets, deletes included. Each device has its own database in a temporary folder.
//!
//!     library_probe <backend url> [--person name]

use std::path::PathBuf;
use std::sync::Arc;
use yozma_cloud::{Cloud, CloudConfig, MemoryCredentials, Provider, sync_library};
use yozma_core::ports::SessionStore;
use yozma_store::{Store, TextKey};
use yozma_stt::network_runtime;

struct Device {
    name: &'static str,
    cloud: Arc<Cloud>,
    store: Store,
}

fn device(name: &'static str, base_url: &str, run: &str) -> Device {
    let dir: PathBuf = std::env::temp_dir().join(format!("yozma-library-probe-{run}-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Each device seals with its own key, as on real phones and computers.
    let key = TextKey::generate();
    let store = Store::open(&dir.join("yozma.db"), Some(key)).unwrap();
    let config = CloudConfig { base_url: base_url.to_string(), app_version: "0.0.0-probe".into() };
    let cloud = Cloud::new(config, Arc::new(MemoryCredentials::default())).unwrap();
    Device { name, cloud, store }
}

fn check(what: &str, ok: bool) {
    println!("{} {what}", if ok { "OK  " } else { "FAIL" });
    if !ok {
        std::process::exit(1);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let base_url = args.next().expect("usage: library_probe <url> [--person name]");
    let run = format!("{}", std::process::id());
    let person = match (args.next().as_deref(), args.next()) {
        (Some("--person"), Some(name)) => name,
        _ => format!("library-probe-{run}"),
    };
    let runtime = network_runtime();
    let (a, b) = (device("a", &base_url, &run), device("b", &base_url, &run));
    let sync = |device: &Device| {
        let report = runtime.block_on(sync_library(&device.cloud, &device.store)).expect("sync");
        println!("     {}: {} in, {} out", device.name, report.pulled, report.pushed);
        report
    };
    for device in [&a, &b] {
        runtime.block_on(device.cloud.sign_in_fake(Provider::Google, &person)).expect("fake sign-in");
    }

    a.store.add_term("Payme", &["peymi".into()]).unwrap();
    a.store.save_snippet(None, "manzil", "Toshkent, Chilonzor 5").unwrap();
    a.store.save_note(None, "ertaga bozorga").unwrap();
    a.store.set_setting("script", "cyrillic").unwrap();
    a.store.set_setting("bar_x", "40").unwrap();
    a.store.save_transform(None, "Qisqa", Some(4), "Qisqaroq qil").unwrap();
    let pushed = sync(&a).pushed;
    check("device A sends its word, snippet, note, setting and transform, and not the Bar's place", pushed == 5);

    let report = sync(&b);
    check("device B, signing in for the first time, gets all five", report.pulled >= 5 && report.settings_changed);
    check(
        "the transform arrives with its digit",
        b.store.transforms().iter().any(|transform| transform.name == "Qisqa" && transform.digit == Some(4)),
    );
    check(
        "the word arrives with how it sounds",
        b.store.dictionary().iter().any(|entry| entry.term == "Payme" && entry.sounds_like == ["peymi"]),
    );
    check(
        "the snippet arrives readable under B's own key",
        b.store.snippet_rows().unwrap().iter().any(|row| row.body == "Toshkent, Chilonzor 5"),
    );
    check("the note arrives", b.store.note_rows().unwrap().iter().any(|row| row.body == "ertaga bozorga"));
    check("the setting arrives", b.store.settings().script == yozma_text::Script::Cyrillic);
    check("the Bar's place stays on A", b.store.hub_setting("bar_x").unwrap().is_none());

    let snippet = b.store.snippet_rows().unwrap()[0].id;
    b.store.delete_snippet(snippet).unwrap();
    b.store.delete_term("Payme").unwrap();
    sync(&b);
    sync(&a);
    check(
        "a delete on B reaches A",
        a.store.snippet_rows().unwrap().is_empty() && !a.store.dictionary().iter().any(|entry| entry.term == "Payme"),
    );
    check("A's note is still there", a.store.note_rows().unwrap().len() == 1);
    let again = sync(&a);
    check("a round with nothing new moves nothing", again.pulled == 0 && again.pushed == 0);
    println!("all good");
}
