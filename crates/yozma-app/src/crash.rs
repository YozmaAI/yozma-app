//! What a crash report may say: which version, and where in the code. A panic's message can quote
//! whatever a value held, dictated text included, so it is never read, let alone sent. No host name
//! and no user either. The report is written at the crash and sent at the next start, because the
//! moment of a crash is no time to trust the network.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const REPORT_FILE: &str = "crash-report.txt";
/// Set when building a release. Without one nothing ever leaves the machine.
const DSN: Option<&str> = option_env!("YOZMA_SENTRY_DSN");

#[derive(Debug, Clone, PartialEq, Eq)]
struct Report {
    version: String,
    location: String,
    thread: String,
}

impl Report {
    fn write(&self) -> String {
        format!("{}\n{}\n{}\n", self.version, self.location, self.thread)
    }

    fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        Some(Self { version: lines.next()?.into(), location: lines.next()?.into(), thread: lines.next()?.into() })
    }
}

fn report_path(data_dir: &Path) -> PathBuf {
    data_dir.join(REPORT_FILE)
}

/// Only the place, whatever the panic was about.
pub(crate) fn install(data_dir: &Path) {
    let path = report_path(data_dir);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map_or_else(|| "unknown".to_string(), |at| format!("{}:{}", at.file(), at.line()));
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        log::error!("panicked at {location} on {thread}");
        let report = Report { version: crate::APP_VERSION.to_string(), location, thread };
        let _ = std::fs::write(&path, report.write());
        previous(info);
    }));
}

#[derive(Debug, PartialEq, Eq)]
struct Dsn {
    envelope_url: String,
    key: String,
}

/// `https://<key>@<host>/<project>`.
fn parse_dsn(dsn: &str) -> Option<Dsn> {
    let rest = dsn.strip_prefix("https://")?;
    let (key, rest) = rest.split_once('@')?;
    let (host, project) = rest.rsplit_once('/')?;
    if key.is_empty() || host.is_empty() || project.is_empty() {
        return None;
    }
    Some(Dsn { envelope_url: format!("https://{host}/api/{project}/envelope/"), key: key.to_string() })
}

/// Everything sent, in one place, so it can be read and tested.
fn envelope(report: &Report, event_id: &str, now_seconds: u64) -> String {
    let header = serde_json::json!({ "event_id": event_id });
    let item = serde_json::json!({ "type": "event" });
    let event = serde_json::json!({
        "event_id": event_id,
        "timestamp": now_seconds,
        "platform": "native",
        "level": "fatal",
        "release": format!("yozma@{}", report.version),
        "message": format!("panic at {}", report.location),
        "tags": { "thread": report.thread },
    });
    format!("{header}\n{item}\n{event}\n")
}

fn now() -> std::time::Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// A report from the last run goes out, if this build knows where to, and is gone either way.
pub(crate) fn send_waiting(data_dir: &Path, runtime: &tokio::runtime::Handle) {
    let path = report_path(data_dir);
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let _ = std::fs::remove_file(&path);
    let Some(report) = Report::read(&text) else { return };
    log::warn!("the last run crashed at {} on {}", report.location, report.thread);
    let Some(dsn) = DSN.and_then(parse_dsn) else { return };
    let time = now();
    let body = envelope(&report, &format!("{:032x}", time.as_nanos()), time.as_secs());
    let auth = format!("Sentry sentry_version=7, sentry_client=yozma/{}, sentry_key={}", report.version, dsn.key);
    runtime.spawn(async move {
        let sent = reqwest::Client::new().post(&dsn.envelope_url).header("x-sentry-auth", auth).body(body).send().await;
        if let Err(error) = sent {
            log::warn!("could not send the crash report: {}", error.without_url());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report { version: "0.1.0".into(), location: "crates/yozma-core/src/engine.rs:42".into(), thread: "yozma-engine".into() }
    }

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        assert_eq!(Report::read(&report().write()), Some(report()));
        assert_eq!(Report::read(""), None);
        assert_eq!(Report::read("only a version\n"), None);
    }

    #[test]
    fn what_is_sent_is_the_version_and_the_place_and_nothing_else() {
        let sent = envelope(&report(), "abc", 1_000);
        let lines: Vec<serde_json::Value> = sent.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(lines.len(), 3);
        let event = lines[2].as_object().unwrap();
        let mut keys: Vec<&str> = event.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["event_id", "level", "message", "platform", "release", "tags", "timestamp"], "a new field is a privacy decision");
        assert_eq!(lines[2]["release"], "yozma@0.1.0");
        assert_eq!(lines[2]["message"], "panic at crates/yozma-core/src/engine.rs:42");
    }

    #[test]
    fn a_panic_leaves_a_report_without_its_message() {
        let dir = std::env::temp_dir().join(format!("yozma-crash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = report_path(&dir);
        let quiet = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        install(&dir);
        let panicked = std::thread::Builder::new().name("test-thread".into()).spawn(|| panic!("MAXFIY MATN")).unwrap().join();
        assert!(panicked.is_err());
        let _ = std::panic::take_hook();
        std::panic::set_hook(quiet);

        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("MAXFIY"), "{written}");
        let report = Report::read(&written).unwrap();
        assert_eq!(report.thread, "test-thread");
        assert!(report.location.contains("crash.rs"), "{}", report.location);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_address_comes_from_the_dsn_and_a_bad_one_means_no_sending() {
        assert_eq!(
            parse_dsn("https://abc123@o1.ingest.sentry.io/456"),
            Some(Dsn { envelope_url: "https://o1.ingest.sentry.io/api/456/envelope/".into(), key: "abc123".into() })
        );
        assert_eq!(parse_dsn("http://abc@host/1"), None, "never in the clear");
        assert_eq!(parse_dsn("https://host/1"), None);
        assert_eq!(parse_dsn(""), None);
    }
}
