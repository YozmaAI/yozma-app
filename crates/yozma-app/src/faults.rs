//! What failed, for us to put right: a crash, a page of the Hub that broke, an update that did not come.
//! Only the version and the place in the code. A panic's message can quote whatever a value held,
//! dictated text included, so it is never read, let alone sent. Written down where it happens and sent
//! when there is a network and an account: the moment of a crash is no time to trust either.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yozma_cloud::{Cloud, Fault, FaultKind};

const CRASH_FILE: &str = "crash-report.txt";
const WAITING_FILE: &str = "faults.json";
/// As many as one request takes. More kinds than this at once say nothing new.
const MOST: usize = 20;
const LONGEST_PLACE: usize = 120;
const EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub struct Faults {
    file: Arc<PathBuf>,
    waiting: Arc<Mutex<Vec<Fault>>>,
}

/// Letters, digits and what paths are made of, the end of it if it is long: that is where the line is.
fn place_of(text: &str) -> String {
    let safe: Vec<char> = text.chars().map(|ch| if ch.is_ascii_alphanumeric() || "_.:/\\ -".contains(ch) { ch } else { '_' }).collect();
    let place: String = safe[safe.len().saturating_sub(LONGEST_PLACE)..].iter().collect();
    if place.trim().is_empty() { "unknown".to_string() } else { place }
}

/// `0.6.0`.
fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| (1..=5).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// One more of these, as part of what is already waiting if it is the same.
fn add(waiting: &mut Vec<Fault>, fault: Fault) {
    let same = |one: &&mut Fault| (one.kind, &one.place, &one.version) == (fault.kind, &fault.place, &fault.version);
    if let Some(known) = waiting.iter_mut().find(same) {
        known.count = known.count.saturating_add(fault.count).min(1_000);
    } else if waiting.len() < MOST {
        waiting.push(fault);
    }
}

/// What was sent leaves; what came meanwhile stays.
fn take_away(waiting: &mut Vec<Fault>, sent: &[Fault]) {
    for fault in sent {
        if let Some(known) =
            waiting.iter_mut().find(|one| (one.kind, &one.place, &one.version) == (fault.kind, &fault.place, &fault.version))
        {
            known.count = known.count.saturating_sub(fault.count);
        }
    }
    waiting.retain(|one| one.count > 0);
}

impl Faults {
    /// Also notes the crash of the run before, if there was one, and watches for one in this run.
    pub(crate) fn start(data_dir: &Path) -> Self {
        let file = data_dir.join(WAITING_FILE);
        let waiting = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let faults = Self { file: Arc::new(file), waiting: Arc::new(Mutex::new(waiting)) };
        let crash = data_dir.join(CRASH_FILE);
        if let Some((version, place)) = std::fs::read_to_string(&crash).ok().as_deref().and_then(|text| text.trim_end().split_once('\n')) {
            // Versions up to 0.5.5 wrote the thread on a third line.
            let place = place.lines().next().unwrap_or_default();
            log::warn!("the last run crashed at {place}");
            faults.keep(Fault { kind: FaultKind::Crash, place: place_of(place), version: version.to_string(), count: 1 });
        }
        let _ = std::fs::remove_file(&crash);
        watch_for_a_crash(crash);
        faults
    }

    pub fn note(&self, kind: FaultKind, place: &str) {
        self.keep(Fault { kind, place: place_of(place), version: crate::APP_VERSION.to_string(), count: 1 });
    }

    fn keep(&self, fault: Fault) {
        // The backend takes nothing else, and one it refuses would hold up the rest for ever.
        if !is_version(&fault.version) {
            return;
        }
        let mut waiting = self.waiting.lock().unwrap();
        add(&mut waiting, fault);
        self.write(&waiting);
    }

    fn write(&self, waiting: &[Fault]) {
        let written = if waiting.is_empty() {
            std::fs::remove_file(&*self.file)
                .or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
        } else {
            std::fs::write(&*self.file, serde_json::json!(waiting).to_string())
        };
        if let Err(error) = written {
            log::warn!("could not keep what failed: {error}");
        }
    }

    /// Runs for the life of the app. The switch for the numbers of use is the one for these too: once it
    /// is off, what waits is forgotten.
    pub(crate) async fn report_forever(self, cloud: Arc<Cloud>, may_tell: impl Fn() -> bool + Send) {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            if !may_tell() {
                let mut waiting = self.waiting.lock().unwrap();
                waiting.clear();
                self.write(&waiting);
            }
            let going = self.waiting.lock().unwrap().clone();
            if !going.is_empty() && cloud.is_signed_in() {
                match cloud.report_faults(&going).await {
                    Ok(()) => {
                        let mut waiting = self.waiting.lock().unwrap();
                        take_away(&mut waiting, &going);
                        self.write(&waiting);
                    }
                    Err(error) => log::info!("what failed could not be told yet: {:?}", error.kind),
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    }
}

/// Only the place, whatever the panic was about.
fn watch_for_a_crash(file: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map_or_else(|| "unknown".to_string(), |at| format!("{}:{}", at.file(), at.line()));
        log::error!("panicked at {place} on {}", std::thread::current().name().unwrap_or("unnamed"));
        let _ = std::fs::write(&file, format!("{}\n{place}\n", crate::APP_VERSION));
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(place: &str, count: u32) -> Fault {
        Fault { kind: FaultKind::Page, place: place.into(), version: "0.6.0".into(), count }
    }

    #[test]
    fn a_place_is_only_a_place() {
        assert_eq!(place_of("crates/yozma-core/src/engine.rs:42"), "crates/yozma-core/src/engine.rs:42");
        assert_eq!(place_of("index-DHwAR1_b.js:1:2045"), "index-DHwAR1_b.js:1:2045");
        assert_eq!(place_of("salom, dünyo\n\"matn\""), "salom_ d_nyo__matn_");
        assert_eq!(place_of(&format!("{}engine.rs:42", "a/".repeat(200))).len(), LONGEST_PLACE);
        assert!(place_of(&format!("{}engine.rs:42", "a/".repeat(200))).ends_with("engine.rs:42"));
        assert_eq!(place_of("  "), "unknown");
    }

    #[test]
    fn a_version_is_three_numbers() {
        assert!(is_version("0.6.0") && is_version("10.20.30"));
        for wrong in ["", "0.6", "0.6.0-dev", "a.b.c", "1.2.3.4", "1..2"] {
            assert!(!is_version(wrong), "{wrong}");
        }
        assert!(is_version(crate::APP_VERSION));
    }

    #[test]
    fn the_same_fault_is_counted_and_what_came_while_sending_stays() {
        let mut waiting = Vec::new();
        for _ in 0..3 {
            add(&mut waiting, fault("a", 1));
        }
        add(&mut waiting, fault("b", 1));
        assert_eq!(waiting, [fault("a", 3), fault("b", 1)]);
        let sent = waiting.clone();
        add(&mut waiting, fault("a", 1));
        take_away(&mut waiting, &sent);
        assert_eq!(waiting, [fault("a", 1)]);
        for number in 0..100 {
            add(&mut waiting, fault(&number.to_string(), 1));
        }
        assert_eq!(waiting.len(), MOST);
    }

    #[test]
    fn a_crash_is_told_at_the_next_start_without_its_message() {
        let dir = std::env::temp_dir().join(format!("yozma-faults-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let quiet = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let first = Faults::start(&dir);
        assert!(first.waiting.lock().unwrap().is_empty());
        assert!(std::thread::spawn(|| panic!("MAXFIY MATN")).join().is_err());
        let second = Faults::start(&dir);
        let _ = std::panic::take_hook();
        std::panic::set_hook(quiet);

        let waiting = second.waiting.lock().unwrap().clone();
        assert_eq!(waiting.len(), 1);
        assert_eq!((waiting[0].kind, waiting[0].count), (FaultKind::Crash, 1));
        assert!(waiting[0].place.contains("faults.rs:"), "{}", waiting[0].place);
        let kept = std::fs::read_to_string(dir.join(WAITING_FILE)).unwrap();
        assert!(!kept.contains("MAXFIY"), "{kept}");
        assert!(!dir.join(CRASH_FILE).exists(), "told once");
        // Left by a version up to 0.5.5.
        std::fs::write(dir.join(CRASH_FILE), "0.5.5\nengine.rs:7\nyozma-engine\n").unwrap();
        let third = Faults::start(&dir);
        assert!(third.waiting.lock().unwrap().iter().any(|one| one.version == "0.5.5" && one.place == "engine.rs:7"));
        let _ = std::panic::take_hook();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
