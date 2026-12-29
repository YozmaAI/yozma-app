//! Claude Code tells Yozma when it is done or waits for the person, by its own hooks. Its app describes
//! itself to nobody while other windows cover it, so there this is the only way to know.
//!
//! A hook is given the whole of what was asked and answered. Here only the name of what happened and the
//! number of the turn are taken from it, and nothing else leaves that process.

use super::{Asked, pipe};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;

/// How Claude Code starts this program, from its settings.
pub const ARGUMENT: &str = "--signal";
pub(super) const TOOL: &str = "signal";
const MAX_HOOK_BYTES: u64 = 16 * 1024 * 1024;
/// `idle_prompt` and the rest are no question.
pub(super) const QUESTIONS: [&str; 4] = ["permission_prompt", "elicitation_dialog", "elicitation_url_dialog", "agent_needs_input"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Began,
    Finished,
    Asks,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signal {
    pub event: Event,
    /// Claude Code's own number of what was asked, the same from beginning to end.
    pub turn: String,
}

impl Signal {
    fn of(hook: &Value) -> Option<Self> {
        let event = match hook["hook_event_name"].as_str()? {
            "UserPromptSubmit" => Event::Began,
            "Stop" => Event::Finished,
            "StopFailure" => Event::Failed,
            "Notification" if QUESTIONS.contains(&hook["notification_type"].as_str()?) => Event::Asks,
            _ => return None,
        };
        Some(Self { event, turn: hook["prompt_id"].as_str()?.into() })
    }

    pub(super) fn from_asked(asked: &Asked) -> Option<Self> {
        (asked.tool == TOOL).then(|| serde_json::from_value(asked.args.clone()).ok())?
    }
}

/// `Yozma --signal`: one hook on the input. Says nothing back: Claude would read it.
pub fn pass_on() {
    let mut hook = String::new();
    if std::io::stdin().take(MAX_HOOK_BYTES).read_to_string(&mut hook).is_err() {
        return;
    }
    if let Some(signal) = serde_json::from_str(&hook).ok().and_then(|hook| Signal::of(&hook)) {
        pipe::notify(&Asked { client: "claude-code".into(), tool: TOOL.into(), args: json!(signal) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_happened_is_taken_from_a_hook() {
        let hook = |name: &str, kind: &str| json!({ "hook_event_name": name, "notification_type": kind, "prompt_id": "p1", "prompt": "maxfiy", "last_assistant_message": "maxfiy" });
        for (name, kind, event) in [
            ("UserPromptSubmit", "", Some(Event::Began)),
            ("Stop", "", Some(Event::Finished)),
            ("StopFailure", "", Some(Event::Failed)),
            ("Notification", "permission_prompt", Some(Event::Asks)),
            ("Notification", "idle_prompt", None),
            ("PreToolUse", "", None),
        ] {
            let signal = Signal::of(&hook(name, kind));
            assert_eq!(signal.as_ref().map(|signal| signal.event), event, "{name} {kind}");
            if let Some(signal) = signal {
                assert_eq!(serde_json::to_value(&signal).unwrap().as_object().unwrap().len(), 2);
                assert!(!serde_json::to_string(&signal).unwrap().contains("maxfiy"));
                let asked = Asked { client: String::new(), tool: TOOL.into(), args: json!(signal) };
                assert_eq!(Signal::from_asked(&asked), Some(signal));
            }
        }
        assert_eq!(Signal::of(&json!({ "hook_event_name": "Stop" })), None, "without a number it is nobody's");
        assert_eq!(Signal::from_asked(&Asked { client: String::new(), tool: "list_meetings".into(), args: Value::Null }), None);
    }
}
