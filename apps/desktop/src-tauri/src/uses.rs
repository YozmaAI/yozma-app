//! What the Hub's pages add to the numbers of use. A page names what happened from this list; anything
//! else it says is not counted.

use std::collections::HashSet;
use std::sync::Mutex;
use tauri::State;
use yozma_app::App;

const PAGES: [&str; 12] =
    ["dictation", "insights", "dictionary", "snippets", "notes", "files", "kotib", "transforms", "settings", "plans", "invite", "help"];
const SETUP: [&str; 17] = [
    "sign_in",
    "source",
    "role",
    "uses",
    "data",
    "access",
    "mic",
    "languages",
    "key",
    "message",
    "email",
    "list",
    "result",
    "savings",
    "plan",
    "invite",
    "done",
];

/// How long a start took, roughly: enough to tell whether a new version made it worse.
pub fn start_of(took: std::time::Duration) -> &'static str {
    match took.as_millis() {
        ..1_500 => "start.fast",
        1_500..4_000 => "start.ok",
        _ => "start.slow",
    }
}

/// The setup's steps seen since Yozma started: going back and forth counts a step once.
#[derive(Default)]
pub struct Reached(Mutex<HashSet<String>>);

fn is_known(name: &str) -> bool {
    match name.split_once('.') {
        Some(("page", page)) => PAGES.contains(&page),
        Some(("setup", step)) => SETUP.contains(&step),
        Some(("feature", what)) => what == "invite",
        _ => false,
    }
}

#[tauri::command]
pub fn used(app: State<'_, App>, reached: State<'_, Reached>, name: String) {
    if !is_known(&name) || (name.starts_with("setup.") && !reached.0.lock().unwrap().insert(name.clone())) {
        return;
    }
    app.store().count_use(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_cannot_add_names_of_its_own() {
        for name in ["page.notes", "setup.sign_in", "setup.done", "feature.invite"] {
            assert!(is_known(name), "{name}");
        }
        for name in ["page.Notes", "page.secret", "setup.", "dictation.ok", "feature.transform", "notes", ""] {
            assert!(!is_known(name), "{name}");
        }
    }
}
