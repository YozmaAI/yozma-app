//! Questions about many made-up meetings, answered by a backend on this computer: the whole way from
//! the sealed database to the server and back. Nothing on the desktop is touched.
//!
//!     recall_probe <backend url> <new data dir> <person> <file with the meetings and the questions>
//!
//! Says "ready" once it is signed in and waits for a line, so that the account can be given a plan.
//! Then a line of JSON for each question.

use serde::Deserialize;
use std::path::Path;
use std::time::{Duration, Instant};
use yozma_app::recall::{self, Recalled};
use yozma_app::{CredentialChoice, Provider, open_store, probe_cloud_link};
use yozma_core::Locale;
use yozma_core::meeting_sync::{CopiedTurn, MeetingCopy, MeetingStore, Part, SyncedMeeting};

#[derive(Deserialize)]
struct Case {
    locale: String,
    meetings: Vec<Held>,
    questions: Vec<Asked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Held {
    id: String,
    title: String,
    started_at: u64,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    summary: Option<serde_json::Value>,
    #[serde(default)]
    people: Vec<(u32, String)>,
    turns: Vec<CopiedTurn>,
}

#[derive(Deserialize)]
struct Asked {
    question: String,
    /// Refers to the one before it.
    #[serde(default)]
    follows: bool,
}

/// Tashkent.
const OFFSET: i32 = 300;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [url, data_dir, person, case] = &args[..] else { panic!("usage: recall_probe <url> <data dir> <person> <case>") };
    let data_dir = Path::new(data_dir);
    let case: Case = serde_json::from_str(&std::fs::read_to_string(case).expect("the case")).expect("the case");
    let locale = Locale::parse(&case.locale).expect("a language");
    let (link, runtime) = probe_cloud_link(url, data_dir, CredentialChoice::Memory);
    link.sign_in_fake(Provider::Google, person).expect("signing in to a backend in fake mode");
    let store = open_store(data_dir, CredentialChoice::Memory).expect("the database");
    let account = (0..100).find_map(|_| {
        std::thread::sleep(Duration::from_millis(100));
        store.hub_setting("library_account").ok().flatten()
    });
    let account = account.expect("the account the meetings belong to");

    let copy = |held: Held| {
        let last = held.turns.last().map_or(0, |turn| turn.start_ms);
        let summary = held.summary.map(|summary| summary.to_string());
        let meeting = MeetingCopy {
            started_at: held.started_at,
            ended_at: held.started_at + last + 10_000,
            title: Part { at: 1, value: held.title },
            notes: Part { at: 1, value: held.notes },
            turns: Part { at: 1, value: held.turns },
            people: Part { at: 1, value: held.people },
            summary: Part { at: 1, value: summary },
            ..MeetingCopy::default()
        };
        SyncedMeeting { id: held.id, updated_at: 1, meeting: Some(meeting) }
    };
    let held: Vec<SyncedMeeting> = case.meetings.into_iter().map(copy).collect();
    assert_eq!(store.apply_meetings(&account, &held).unwrap(), held.len());
    println!("ready");
    std::io::stdin().read_line(&mut String::new()).unwrap();

    for Asked { question, follows } in case.questions {
        if !follows {
            store.delete_recalls().unwrap();
        }
        let (mut words, mut looked_ms, mut sizes) = (None, 0, None);
        let began = Instant::now();
        let done = runtime.block_on(async {
            let (asked, wanted) = recall::look_for(&store, &link, &question, locale, OFFSET).await?;
            let looking = Instant::now();
            let found = recall::gather(&store, &wanted, OFFSET).map_err(|_| "failed")?;
            looked_ms = looking.elapsed().as_millis() as u64;
            words = Some((wanted.words, wanted.from, wanted.to));
            sizes = Some((found.len(), found.iter().map(|one| one.words.turns.len()).sum::<usize>()));
            recall::answer(&store, &link, &question, locale, asked, found).await
        });
        let kept = store.recalls().unwrap().pop().map(|one| serde_json::from_str::<Recalled>(&one.said).unwrap());
        let kept = kept.filter(|_| done.is_ok());
        let said = serde_json::json!({
            "question": question,
            "problem": done.err(),
            "ms": began.elapsed().as_millis() as u64,
            "lookedMs": looked_ms,
            "words": words,
            "sent": sizes,
            "answer": kept.as_ref().map(|kept| &kept.answer),
            "sources": kept.map(|kept| kept.sources),
        });
        println!("{said}");
    }
}
