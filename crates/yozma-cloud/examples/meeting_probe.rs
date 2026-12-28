//! Kotib's meetings between two computers of one account, over a real backend running here in fake mode,
//! each with a database of its own. The account has to be on Pro, so its name is given:
//!     cargo run -p yozma-cloud --example meeting_probe -- http://127.0.0.1:8787 someone

use std::sync::Arc;
use yozma_cloud::history::meetings::sync_meetings;
use yozma_cloud::history::{HistorySync, HistorySyncError, TurnedOn, approve, history_status, turn_on};
use yozma_cloud::{Cloud, CloudConfig, MemoryCredentials, Provider};
use yozma_core::library::LibraryStore;
use yozma_core::meeting_sync::MeetingStore;
use yozma_store::{MeetingSide, MeetingTurn, Store, TextKey};

struct Computer {
    cloud: Arc<Cloud>,
    store: Store,
    account: String,
    path: std::path::PathBuf,
}

impl Drop for Computer {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

async fn computer(base_url: &str, who: &str, key: u8) -> Computer {
    let config = CloudConfig { base_url: base_url.into(), app_version: "0.6.1".into() };
    let cloud = Cloud::new(config, Arc::new(MemoryCredentials::default())).unwrap();
    cloud.sign_in_fake(Provider::Google, who).await.unwrap();
    let path = std::env::temp_dir().join(format!("yozma-meeting-probe-{key}-{}.db", std::process::id()));
    let store = Store::open(&path, Some(TextKey::from_bytes([key; 32]))).unwrap();
    let account = cloud.identity().await.unwrap().account;
    store.adopt_account(&account);
    Computer { cloud, store, account, path }
}

impl Computer {
    async fn round(&self) -> yozma_cloud::history::HistoryReport {
        sync_meetings(&self.cloud, &self.store, &self.store).await.unwrap()
    }
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let (base_url, who) = (args.next().expect("the backend's address"), args.next().expect("whose account"));
    let (work, home) = (computer(&base_url, &who, 1).await, computer(&base_url, &who, 2).await);

    let first = turn_on(&work.cloud, &work.store).await;
    if first == Err(HistorySyncError::NotOnPlan) {
        println!("not on a plan with sync: put {} on Pro and run this again", work.account);
        return;
    }
    assert!(matches!(first.unwrap(), TurnedOn::First { .. }), "this account had a key already: use another name");
    let TurnedOn::WaitingForApproval { code } = turn_on(&home.cloud, &home.store).await.unwrap() else { panic!("it has to wait") };
    let HistorySync::On(details) = history_status(&work.cloud, &work.store).await.unwrap() else { panic!("on") };
    println!("the plan has meetings: {:?}", details.meetings);
    assert!(details.meetings.is_some_and(|meetings| meetings.allowed));
    approve(&work.cloud, &work.store, &details.waiting[0], &code).await.unwrap();
    assert!(matches!(history_status(&home.cloud, &home.store).await.unwrap(), HistorySync::On(_)));
    for computer in [&work, &home] {
        computer.store.set_meetings_synced(&computer.account, true);
    }

    // Twelve, more than come in one page, and one of three hours.
    let mut ids = Vec::new();
    for index in 0..12_u64 {
        let id = work.store.start_meeting().unwrap().unwrap();
        for turn in 0..if index == 0 { 2_000 } else { 20 } {
            let side = if turn % 2 == 0 { MeetingSide::You } else { MeetingSide::Them };
            let text = format!("{turn}-gap: şartnoma, narx va muddat haqida {index}-uçraşuvda kelişdik");
            work.store.add_meeting_turn(id, &MeetingTurn { side, start_ms: turn * 5_000, text, person: None }).unwrap();
        }
        work.store.end_meeting(id).unwrap();
        ids.push(id);
    }
    let started = std::time::Instant::now();
    println!("up:   {:?} in {:?}", work.round().await, started.elapsed());
    let started = std::time::Instant::now();
    println!("down: {:?} in {:?}", home.round().await, started.elapsed());
    let there = home.store.meetings(50).unwrap();
    assert_eq!(there.len(), 12);
    let long = there.iter().map(|row| home.store.meeting(row.id).unwrap().unwrap()).find(|meeting| meeting.turns.len() == 2_000).unwrap();
    assert_eq!(long.turns, work.store.meeting(ids[0]).unwrap().unwrap().turns);

    // Changed on both at once.
    home.store.set_meeting_title(long.id, "Şartnoma").unwrap();
    home.store.add_meeting_answer(long.id, r#"{"question":"Narxi?","answer":"Kelişdik"}"#).unwrap();
    work.store.set_meeting_notes(ids[0], "Muhr").unwrap();
    for computer in [&home, &work, &home] {
        computer.round().await;
    }
    for (computer, id) in [(&home, long.id), (&work, ids[0])] {
        let meeting = computer.store.meeting(id).unwrap().unwrap();
        assert_eq!((meeting.title.as_str(), meeting.notes.as_str(), meeting.answers.len()), ("Şartnoma", "Muhr", 1));
    }

    home.store.delete_meetings().unwrap();
    home.round().await;
    work.round().await;
    assert!(work.store.meetings(50).unwrap().is_empty());
    let HistorySync::On(details) = history_status(&work.cloud, &work.store).await.unwrap() else { panic!("on") };
    println!("left there: {:?}", details.meetings);
    println!("all good");
}
