//! What a dictation adds to the numbers of use: whether it worked, who heard it and how long the text
//! took. Read from its record, which is saved many times over, and counted once.

use yozma_core::record::SessionRecord;

/// The provider's name for speech heard on this computer, `yozma_local::PROVIDER`. That crate is in a
/// build only with `local-stt`.
const ON_DEVICE: &str = "tinyasr";

#[derive(Default)]
pub(crate) struct Uses {
    session: String,
    counted: Vec<String>,
}

fn wait(ms: u64) -> &'static str {
    match ms {
        ..1_000 => "wait.under1s",
        1_000..2_000 => "wait.1to2s",
        2_000..4_000 => "wait.2to4s",
        _ => "wait.over4s",
    }
}

fn names(record: &SessionRecord) -> Vec<String> {
    let heard = if record.stt_provider == ON_DEVICE { "dictation.device" } else { "dictation.server" };
    let failed = record.error_code.map(|code| format!("dictation.fail.{}", code.to_ascii_lowercase()));
    match record.state.as_str() {
        "done" => {
            let took = record.latency.release_to_text_ms.map(|ms| wait(ms).to_string());
            ["dictation.ok".to_string(), heard.to_string()].into_iter().chain(took).collect()
        }
        // The words came, but not to their place: they wait on the clipboard, and the code says why.
        "copied" => ["dictation.copied".to_string(), heard.to_string()].into_iter().chain(failed).collect(),
        "failed" => failed.into_iter().collect(),
        _ => Vec::new(),
    }
}

impl Uses {
    /// What this record adds. One that failed and then worked on a second try adds both, once each.
    pub(crate) fn of(&mut self, record: &SessionRecord) -> Vec<String> {
        if self.session != record.id {
            self.session.clone_from(&record.id);
            self.counted.clear();
        }
        let new: Vec<String> = names(record).into_iter().filter(|name| !self.counted.contains(name)).collect();
        self.counted.extend(new.iter().cloned());
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_core::record::LatencyReport;

    fn record(id: &str, state: &str, error_code: Option<&'static str>, took: Option<u64>) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            state: state.into(),
            stt_provider: "tinyasr".into(),
            error_code,
            latency: LatencyReport { release_to_text_ms: took, ..LatencyReport::default() },
            ..SessionRecord::default()
        }
    }

    #[test]
    fn a_dictation_is_counted_once_however_often_it_is_saved() {
        let mut uses = Uses::default();
        assert!(uses.of(&record("a", "recording", None, None)).is_empty());
        assert_eq!(uses.of(&record("a", "done", None, Some(700))), ["dictation.ok", "dictation.device", "wait.under1s"]);
        assert!(uses.of(&record("a", "done", None, Some(700))).is_empty(), "saved again when undone");
        assert_eq!(uses.of(&record("b", "done", None, Some(4_000))), ["dictation.ok", "dictation.device", "wait.over4s"]);
    }

    #[test]
    fn a_second_try_that_works_counts_beside_the_first_that_did_not() {
        let mut uses = Uses::default();
        assert_eq!(uses.of(&record("a", "failed", Some("STT_TIMEOUT"), None)), ["dictation.fail.stt_timeout"]);
        let mut again = record("a", "done", None, Some(1_500));
        again.stt_provider = "backend-file".into();
        assert_eq!(uses.of(&again), ["dictation.ok", "dictation.server", "wait.1to2s"]);
    }

    #[test]
    fn text_left_on_the_clipboard_says_why() {
        let names = Uses::default().of(&record("a", "copied", Some("TARGET_FOCUS_CHANGED"), None));
        assert_eq!(names, ["dictation.copied", "dictation.device", "dictation.fail.target_focus_changed"]);
        assert!(Uses::default().of(&record("a", "cancelled", None, None)).is_empty());
    }
}
