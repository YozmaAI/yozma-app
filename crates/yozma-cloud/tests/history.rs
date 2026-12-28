//! The history sync between two devices of one account, against a small backend that keeps its
//! state the way the real one does (apps/api/src/routes/sync.ts): sealed key per device, one
//! recovery envelope, items by revision, the later change winning.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use yozma_cloud::history::{self, HistorySync, HistorySyncError, TurnedOn};
use yozma_cloud::{Cloud, CloudConfig, CredentialStore, MemoryCredentials};
use yozma_core::history_sync::{HistoryCursor, HistoryEntry, HistoryStore, SyncSecret, SyncedEntry};
use yozma_core::library::LibraryStore;
use yozma_core::meeting_sync::MeetingStore;
use yozma_store::{MeetingSide, MeetingTurn, Store, TextKey};

const ACCOUNT: &str = "acct-1";

/// updatedAt, blob, rev
type Stored = (u64, Option<String>, u64);
/// updatedAt, entry, sent
type Local = (u64, Option<HistoryEntry>, bool);

#[derive(Default)]
struct Server {
    plan_allows: bool,
    key_version: Option<u32>,
    /// device → public key
    devices: BTreeMap<String, String>,
    envelopes: HashMap<String, String>,
    recovery: Option<Value>,
    items: BTreeMap<String, Stored>,
    meetings: BTreeMap<String, Stored>,
    /// The plan has Kotib's meetings too.
    meetings_allowed: bool,
    rev: u64,
    limit_items: Option<usize>,
}

fn token_for(device: &str) -> String {
    let payload = URL_SAFE_NO_PAD.encode(json!({ "sub": ACCOUNT, "did": device }).to_string());
    format!("eyJhbGciOiJIUzI1NiJ9.{payload}.c2ln")
}

fn error(status: u16, code: &str) -> (u16, Value) {
    (status, json!({ "error": { "code": code } }))
}

impl Server {
    fn handle(&mut self, method: &str, path: &str, device: Option<&str>, body: &Value) -> (u16, Value) {
        if path == "/v1/auth/refresh" {
            let refresh = body["refreshToken"].as_str().unwrap_or_default();
            let device = refresh.trim_start_matches("refresh-");
            return (200, json!({ "accessToken": token_for(device), "accessExpiresInSeconds": 900, "refreshToken": refresh }));
        }
        let Some(device) = device else { return error(401, "AUTH_EXPIRED") };
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let open = (method == "GET" && route == "/v1/sync/state") || (method == "DELETE" && route == "/v1/sync");
        if !open && !self.plan_allows {
            return error(403, "PLAN_REQUIRED");
        }
        let kv = self.key_version;
        match (method, route) {
            ("GET", "/v1/sync/state") => {
                let pending: Vec<Value> = self
                    .devices
                    .iter()
                    .filter(|(id, _)| !self.envelopes.contains_key(*id))
                    .map(|(id, key)| json!({ "deviceId": id, "publicKey": key, "platform": "windows", "registeredAt": 1 }))
                    .collect();
                (
                    200,
                    json!({
                        "keyVersion": kv,
                        "device": { "registered": self.devices.contains_key(device), "hasEnvelope": self.envelopes.contains_key(device) },
                        "recovery": self.recovery.is_some(),
                        "pending": pending,
                        "usage": { "items": self.items.values().filter(|item| item.1.is_some()).count(), "bytes": 0, "limitItems": self.limit_items, "limitBytes": null },
                        "allowed": self.plan_allows,
                        "meetings": { "allowed": self.meetings_allowed, "items": self.meetings.len(), "bytes": 0, "limitItems": 9, "limitBytes": 9 },
                    }),
                )
            }
            ("PUT", "/v1/sync/device") => {
                let key = body["publicKey"].as_str().unwrap().to_string();
                if self.devices.get(device) != Some(&key) {
                    self.envelopes.remove(device);
                    self.devices.insert(device.to_string(), key);
                }
                (204, Value::Null)
            }
            ("POST", "/v1/sync/key") => {
                if !self.devices.contains_key(device) {
                    return error(400, "BAD_REQUEST");
                }
                if kv.is_some() {
                    return error(409, "CONFLICT");
                }
                self.key_version = Some(1);
                self.envelopes.insert(device.to_string(), body["envelope"].as_str().unwrap().to_string());
                if !body["recovery"].is_null() {
                    self.recovery =
                        Some(json!({ "keyVersion": 1, "envelope": body["recovery"]["envelope"], "kdf": body["recovery"]["kdf"] }));
                }
                (204, Value::Null)
            }
            ("GET", "/v1/sync/envelope") => match self.envelopes.get(device) {
                Some(envelope) => (200, json!({ "keyVersion": 1, "envelope": envelope })),
                None => error(404, "NOT_FOUND"),
            },
            ("GET", "/v1/sync/recovery") => match &self.recovery {
                Some(recovery) => (200, recovery.clone()),
                None => error(404, "NOT_FOUND"),
            },
            ("PUT", "/v1/sync/recovery") => {
                if !self.envelopes.contains_key(device) {
                    return error(403, "ACCESS_RESTRICTED");
                }
                self.recovery = Some(body.clone());
                (204, Value::Null)
            }
            ("PUT", target) if target.starts_with("/v1/sync/envelopes/") => {
                if !self.envelopes.contains_key(device) {
                    return error(403, "ACCESS_RESTRICTED");
                }
                let target = target.trim_start_matches("/v1/sync/envelopes/");
                if !self.devices.contains_key(target) {
                    return error(404, "NOT_FOUND");
                }
                self.envelopes.insert(target.to_string(), body["envelope"].as_str().unwrap().to_string());
                (204, Value::Null)
            }
            (_, "/v1/sync/meetings") if !self.meetings_allowed => error(403, "PLAN_REQUIRED"),
            ("GET", "/v1/sync/history" | "/v1/sync/meetings") => {
                let kept = if route.ends_with("meetings") { &self.meetings } else { &self.items };
                let since: u64 = query.trim_start_matches("since=").parse().unwrap_or(0);
                let mut page: Vec<(&String, &Stored)> = kept.iter().filter(|(_, item)| item.2 > since).collect();
                page.sort_by_key(|(_, item)| item.2);
                let more = page.len() > 2;
                page.truncate(2);
                let cursor = page.last().map_or(since, |(_, item)| item.2);
                let items: Vec<Value> = page
                    .iter()
                    .map(|(id, (updated, blob, _))| {
                        let mut item = json!({ "id": id, "updatedAt": updated, "keyVersion": 1 });
                        if let Some(blob) = blob {
                            item["blob"] = json!(blob);
                        }
                        item
                    })
                    .collect();
                (200, json!({ "account": ACCOUNT, "cursor": cursor, "more": more, "items": items }))
            }
            ("PUT", "/v1/sync/history") => {
                let mut applied = 0;
                for item in body["items"].as_array().unwrap() {
                    let id = item["id"].as_str().unwrap().to_string();
                    let updated = item["updatedAt"].as_u64().unwrap();
                    let blob = item["blob"].as_str().map(String::from);
                    let alive = self.items.values().filter(|stored| stored.1.is_some()).count();
                    if blob.is_some() && self.limit_items.is_some_and(|limit| alive >= limit) && !self.items.contains_key(&id) {
                        return error(429, "QUOTA_EXCEEDED");
                    }
                    if self.items.get(&id).is_none_or(|stored| updated > stored.0) {
                        self.rev += 1;
                        self.items.insert(id, (updated, blob, self.rev));
                        applied += 1;
                    }
                }
                (200, json!({ "applied": applied }))
            }
            ("PUT", "/v1/sync/meetings") => {
                for item in body["items"].as_array().unwrap() {
                    let (id, updated) = (item["id"].as_str().unwrap().to_string(), item["updatedAt"].as_u64().unwrap());
                    if self.meetings.get(&id).is_none_or(|stored| updated > stored.0) {
                        self.rev += 1;
                        self.meetings.insert(id, (updated, item["blob"].as_str().map(String::from), self.rev));
                    }
                }
                (200, json!({ "applied": 1 }))
            }
            ("DELETE", "/v1/sync") => {
                *self = Server { plan_allows: self.plan_allows, meetings_allowed: self.meetings_allowed, ..Default::default() };
                (204, Value::Null)
            }
            _ => error(404, "NOT_FOUND"),
        }
    }
}

type Shared = Arc<Mutex<Server>>;

fn start(runtime: &Runtime, server: Server) -> (String, Shared) {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = listener.local_addr().unwrap();
    let shared: Shared = Arc::new(Mutex::new(server));
    let state = shared.clone();
    runtime.spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let state = state.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = vec![0u8; 65536];
                loop {
                    let header_end = loop {
                        if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                            break at;
                        }
                        let read = stream.read(&mut chunk).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        buffer.extend_from_slice(&chunk[..read]);
                    };
                    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                    let mut lines = head.lines();
                    let mut first = lines.next().unwrap_or_default().split(' ');
                    let (method, path) = (first.next().unwrap_or_default().to_string(), first.next().unwrap_or_default().to_string());
                    let headers: Vec<(String, String)> = lines
                        .filter_map(|line| line.split_once(": "))
                        .map(|(key, value)| (key.to_ascii_lowercase(), value.to_string()))
                        .collect();
                    let length: usize =
                        headers.iter().find(|(key, _)| key == "content-length").map_or(0, |(_, value)| value.parse().unwrap());
                    let start = header_end + 4;
                    while buffer.len() < start + length {
                        let read = stream.read(&mut chunk).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        buffer.extend_from_slice(&chunk[..read]);
                    }
                    let body: Value = serde_json::from_slice(&buffer[start..start + length]).unwrap_or(Value::Null);
                    buffer.drain(..start + length);
                    let device = headers.iter().find(|(key, _)| key == "authorization").and_then(|(_, value)| {
                        let token = value.trim_start_matches("Bearer ");
                        let payload = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
                        serde_json::from_slice::<Value>(&payload).ok()?["did"].as_str().map(String::from)
                    });
                    let (status, reply) = state.lock().unwrap().handle(&method, &path, device.as_deref(), &body);
                    let reply = if reply.is_null() { String::new() } else { reply.to_string() };
                    let code = serde_json::from_str::<Value>(&reply)
                        .ok()
                        .and_then(|value| value["error"]["code"].as_str().map(|code| format!("x-yozma-error: {code}\r\n")))
                        .unwrap_or_default();
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{code}content-length: {}\r\n\r\n{reply}",
                        reply.len()
                    );
                    if stream.write_all(response.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    (format!("http://{address}"), shared)
}

/// One device's history and secrets.
#[derive(Default)]
struct Device {
    items: Mutex<BTreeMap<String, Local>>,
    cursor: Mutex<HistoryCursor>,
    secrets: Mutex<HashMap<&'static str, [u8; 32]>>,
}

fn name(which: SyncSecret) -> &'static str {
    match which {
        SyncSecret::Device => "device",
        SyncSecret::History => "history",
    }
}

impl Device {
    fn dictate(&self, id: &str, text: &str, at: u64) {
        let entry =
            HistoryEntry { text: text.into(), created_at: at, app: "chat".into(), words: 2, language: "uz-UZ".into(), duration_ms: 900 };
        self.items.lock().unwrap().insert(id.into(), (at, Some(entry), false));
    }

    fn delete(&self, id: &str, at: u64) {
        self.items.lock().unwrap().insert(id.into(), (at, None, false));
    }

    fn texts(&self) -> Vec<String> {
        self.items.lock().unwrap().values().filter_map(|(_, entry, _)| entry.as_ref().map(|entry| entry.text.clone())).collect()
    }
}

impl HistoryStore for Device {
    fn history_cursor(&self) -> HistoryCursor {
        self.cursor.lock().unwrap().clone()
    }

    fn set_history_cursor(&self, account: &str, cursor: u64) {
        *self.cursor.lock().unwrap() = HistoryCursor { account: Some(account.into()), cursor };
    }

    fn pending_history(&self, _account: &str, limit: usize) -> Vec<SyncedEntry> {
        self.items
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, item)| !item.2)
            .take(limit)
            .map(|(id, (updated, entry, _))| SyncedEntry { id: id.clone(), updated_at: *updated, entry: entry.clone() })
            .collect()
    }

    fn mark_history_sent(&self, items: &[SyncedEntry]) {
        let mut mine = self.items.lock().unwrap();
        for item in items {
            if let Some(stored) = mine.get_mut(&item.id)
                && stored.0 == item.updated_at
            {
                stored.2 = true;
            }
        }
    }

    fn apply_history(&self, _account: &str, items: &[SyncedEntry]) -> Result<usize, String> {
        let mut mine = self.items.lock().unwrap();
        let mut changed = 0;
        for item in items {
            if mine.get(&item.id).is_none_or(|stored| item.updated_at > stored.0) {
                mine.insert(item.id.clone(), (item.updated_at, item.entry.clone(), true));
                changed += 1;
            }
        }
        Ok(changed)
    }

    fn send_history_again(&self, account: &str) {
        self.set_history_cursor(account, 0);
        self.items.lock().unwrap().values_mut().for_each(|item| item.2 = false);
    }

    fn sync_secret(&self, _account: &str, which: SyncSecret) -> Option<[u8; 32]> {
        self.secrets.lock().unwrap().get(name(which)).copied()
    }

    fn set_sync_secret(&self, _account: &str, which: SyncSecret, value: Option<[u8; 32]>) {
        let mut secrets = self.secrets.lock().unwrap();
        match value {
            Some(value) => secrets.insert(name(which), value),
            None => secrets.remove(name(which)),
        };
    }
}

fn cloud(url: &str, device: &str) -> Arc<Cloud> {
    let credentials = Arc::new(MemoryCredentials::default());
    credentials.save(&format!("refresh-{device}"));
    Cloud::new(CloudConfig { base_url: url.into(), app_version: "0.1.0-test".into() }, credentials).unwrap()
}

#[test]
fn the_first_device_makes_the_key_the_second_waits_and_is_approved_by_its_digits() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, ..Default::default() });
    let (laptop, phone) = (cloud(&url, "laptop"), cloud(&url, "phone"));
    let (laptop_store, phone_store) = (Device::default(), Device::default());

    let TurnedOn::First { recovery_code } = runtime.block_on(history::turn_on(&laptop, &laptop_store)).unwrap() else { panic!("first") };
    assert_eq!(recovery_code.len(), 39);
    let TurnedOn::WaitingForApproval { code } = runtime.block_on(history::turn_on(&phone, &phone_store)).unwrap() else { panic!("waits") };

    let HistorySync::On(details) = runtime.block_on(history::history_status(&laptop, &laptop_store)).unwrap() else { panic!("on") };
    assert_eq!(details.waiting.len(), 1);
    let waiting = &details.waiting[0];
    // Both devices show the same digits, and only those approve.
    assert_eq!(waiting.code, code);
    assert_eq!(runtime.block_on(history::approve(&laptop, &laptop_store, waiting, "000000")), Err(HistorySyncError::WrongCode));
    runtime.block_on(history::approve(&laptop, &laptop_store, waiting, &code)).unwrap();

    assert!(matches!(runtime.block_on(history::history_status(&phone, &phone_store)).unwrap(), HistorySync::On(_)));
    assert_eq!(phone_store.sync_secret(ACCOUNT, SyncSecret::History), laptop_store.sync_secret(ACCOUNT, SyncSecret::History));
    assert_eq!(server.lock().unwrap().envelopes.len(), 2);
}

#[test]
fn what_one_device_says_reaches_the_other_and_the_server_never_sees_it() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, ..Default::default() });
    let (laptop, phone) = (cloud(&url, "laptop"), cloud(&url, "phone"));
    let (laptop_store, phone_store) = (Device::default(), Device::default());
    runtime.block_on(history::turn_on(&laptop, &laptop_store)).unwrap();
    let TurnedOn::WaitingForApproval { code } = runtime.block_on(history::turn_on(&phone, &phone_store)).unwrap() else { panic!() };
    let HistorySync::On(details) = runtime.block_on(history::history_status(&laptop, &laptop_store)).unwrap() else { panic!() };
    runtime.block_on(history::approve(&laptop, &laptop_store, &details.waiting[0], &code)).unwrap();
    runtime.block_on(history::history_status(&phone, &phone_store)).unwrap();

    for (index, text) in ["Salom dunyo", "Ertaga uçraşamiz", "Hisobotni yuboraman"].iter().enumerate() {
        laptop_store.dictate(&format!("00000000-0000-4000-8000-00000000000{index}"), text, 100 + index as u64);
    }
    let sent = runtime.block_on(history::sync_history(&laptop, &laptop_store)).unwrap();
    assert_eq!(sent.pushed, 3);
    // Pages of two, as the backend may page.
    let got = runtime.block_on(history::sync_history(&phone, &phone_store)).unwrap();
    assert_eq!(got.pulled, 3);
    assert_eq!(phone_store.texts(), ["Salom dunyo", "Ertaga uçraşamiz", "Hisobotni yuboraman"]);

    let stored = server.lock().unwrap().items.values().filter_map(|item| item.1.clone()).collect::<Vec<_>>().join(" ");
    let opened = stored
        .split(' ')
        .filter_map(|blob| STANDARD.decode(blob).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
        .collect::<String>();
    assert!(!opened.contains("Salom"), "the server holds only ciphertext");

    // A deletion on the phone reaches the laptop.
    phone_store.delete("00000000-0000-4000-8000-000000000000", 500);
    runtime.block_on(history::sync_history(&phone, &phone_store)).unwrap();
    runtime.block_on(history::sync_history(&laptop, &laptop_store)).unwrap();
    assert_eq!(laptop_store.texts(), ["Ertaga uçraşamiz", "Hisobotni yuboraman"]);
}

#[test]
fn the_recovery_code_opens_the_history_on_a_new_device_and_a_wrong_one_does_not() {
    let runtime = Runtime::new().unwrap();
    let (url, _) = start(&runtime, Server { plan_allows: true, ..Default::default() });
    let (laptop, fresh) = (cloud(&url, "laptop"), cloud(&url, "fresh"));
    let (laptop_store, fresh_store) = (Device::default(), Device::default());
    let TurnedOn::First { recovery_code } = runtime.block_on(history::turn_on(&laptop, &laptop_store)).unwrap() else { panic!() };
    laptop_store.dictate("00000000-0000-4000-8000-0000000000aa", "Eski yozuv", 10);
    runtime.block_on(history::sync_history(&laptop, &laptop_store)).unwrap();

    runtime.block_on(history::turn_on(&fresh, &fresh_store)).unwrap();
    assert_eq!(runtime.block_on(history::sync_history(&fresh, &fresh_store)), Err(HistorySyncError::NoKey));
    let wrong = "AAAA-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA";
    assert_eq!(runtime.block_on(history::recover(&fresh, &fresh_store, wrong)), Err(HistorySyncError::WrongCode));
    runtime.block_on(history::recover(&fresh, &fresh_store, &recovery_code.to_lowercase())).unwrap();
    runtime.block_on(history::sync_history(&fresh, &fresh_store)).unwrap();
    assert_eq!(fresh_store.texts(), ["Eski yozuv"]);
}

#[test]
fn a_plan_without_it_says_so_and_a_full_history_stops_the_push() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: false, ..Default::default() });
    let laptop = cloud(&url, "laptop");
    let store = Device::default();
    assert_eq!(runtime.block_on(history::history_status(&laptop, &store)).unwrap(), HistorySync::NotOnPlan);
    assert_eq!(runtime.block_on(history::turn_on(&laptop, &store)), Err(HistorySyncError::NotOnPlan));

    {
        let mut server = server.lock().unwrap();
        server.plan_allows = true;
        server.limit_items = Some(1);
    }
    runtime.block_on(history::turn_on(&laptop, &store)).unwrap();
    store.dictate("00000000-0000-4000-8000-000000000001", "bir", 1);
    store.dictate("00000000-0000-4000-8000-000000000002", "ikki", 2);
    assert_eq!(runtime.block_on(history::sync_history(&laptop, &store)), Err(HistorySyncError::Full));
}

#[test]
fn starting_over_forgets_the_key_everywhere() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, ..Default::default() });
    let laptop = cloud(&url, "laptop");
    let store = Device::default();
    runtime.block_on(history::turn_on(&laptop, &store)).unwrap();
    runtime.block_on(history::start_over(&laptop, &store)).unwrap();
    assert_eq!(store.sync_secret(ACCOUNT, SyncSecret::History), None);
    assert_eq!(server.lock().unwrap().key_version, None);
    assert!(matches!(runtime.block_on(history::history_status(&laptop, &store)).unwrap(), HistorySync::Off { .. }));
}

/// A computer with Kotib: a real database of its own, sealed with its own key.
struct Computer {
    cloud: Arc<Cloud>,
    store: Store,
    path: std::path::PathBuf,
}

impl Computer {
    fn new(url: &str, device: &str, key: u8) -> Self {
        let path = std::env::temp_dir().join(format!("yozma-meetings-over-the-wire-{device}-{}.db", std::process::id()));
        let computer = Self { cloud: cloud(url, device), store: Store::open(&path, Some(TextKey::from_bytes([key; 32]))).unwrap(), path };
        computer.store.adopt_account(ACCOUNT);
        computer
    }

    fn round(&self, runtime: &Runtime) -> history::HistoryReport {
        runtime.block_on(history::meetings::sync_meetings(&self.cloud, &self.store, &self.store)).unwrap()
    }

    fn meeting(&self) -> yozma_store::Meeting {
        let ids = self.store.meeting_ids(10).unwrap();
        assert_eq!(ids.len(), 1);
        self.store.meeting(ids[0]).unwrap().unwrap()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

#[test]
fn a_meeting_recorded_on_one_computer_is_read_on_another_and_the_server_never_sees_it() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, meetings_allowed: true, ..Default::default() });
    let (work, home) = (Computer::new(&url, "work", 1), Computer::new(&url, "home", 2));
    let TurnedOn::First { recovery_code } = runtime.block_on(history::turn_on(&work.cloud, &work.store)).unwrap() else { panic!("first") };
    runtime.block_on(history::turn_on(&home.cloud, &home.store)).unwrap();
    runtime.block_on(history::recover(&home.cloud, &home.store, &recovery_code)).unwrap();

    let id = work.store.start_meeting().unwrap().unwrap();
    for (start_ms, side, text) in [(0, MeetingSide::You, "Şartnomani imzolaymiz"), (4_000, MeetingSide::Them, "Juma kuni")] {
        work.store.add_meeting_turn(id, &MeetingTurn { side, start_ms, text: text.into(), person: None }).unwrap();
    }
    work.store.end_meeting(id).unwrap();
    // Not asked for, nothing goes.
    assert_eq!(work.round(&runtime), history::HistoryReport::default());
    assert!(server.lock().unwrap().meetings.is_empty());

    for computer in [&work, &home] {
        computer.store.set_meetings_synced(ACCOUNT, true);
    }
    assert_eq!(work.round(&runtime).pushed, 1);
    assert_eq!(home.round(&runtime).pulled, 1);
    assert_eq!(home.meeting().turns, work.meeting().turns);
    // Its own meeting comes back from the server once, and changes nothing.
    assert_eq!(work.round(&runtime), history::HistoryReport::default());

    let kept = server.lock().unwrap().meetings.values().filter_map(|item| item.1.clone()).collect::<String>();
    let kept = String::from_utf8_lossy(&STANDARD.decode(kept).unwrap()).to_string();
    assert!(!kept.contains("imzolaymiz") && !kept.contains("Juma"), "the server holds only ciphertext");

    home.store.set_meeting_title(home.meeting().id, "Şartnoma").unwrap();
    work.store.set_meeting_notes(id, "Muhrni olib boriş").unwrap();
    for computer in [&home, &work, &home, &work] {
        computer.round(&runtime);
    }
    for computer in [&home, &work] {
        assert_eq!((computer.meeting().title.as_str(), computer.meeting().notes.as_str()), ("Şartnoma", "Muhrni olib boriş"));
    }

    home.store.delete_meeting(home.meeting().id).unwrap();
    home.round(&runtime);
    work.round(&runtime);
    assert!(work.store.meeting_ids(10).unwrap().is_empty());
}

#[test]
fn starting_over_sends_everything_again_under_the_new_key() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, meetings_allowed: true, ..Default::default() });
    let work = Computer::new(&url, "work-again", 1);
    let nothing_pulled = |_| {};
    let runner = history::HistorySyncRunner::start(
        runtime.handle(),
        work.cloud.clone(),
        Arc::new(work.store.clone()),
        Some(Arc::new(work.store.clone())),
        nothing_pulled,
    );
    let id = work.store.start_meeting().unwrap().unwrap();
    work.store.end_meeting(id).unwrap();
    // Turned on for the first time, it takes the meetings along.
    runtime.block_on(runner.turn_on(true)).unwrap();
    assert_eq!(runtime.block_on(runner.meetings_wanted()), Ok(Some(true)));
    runtime.block_on(runner.now()).unwrap();
    let first = server.lock().unwrap().meetings.clone();
    assert_eq!(first.len(), 1);

    runtime.block_on(runner.start_over()).unwrap();
    assert!(server.lock().unwrap().meetings.is_empty());
    runtime.block_on(runner.turn_on(true)).unwrap();
    runtime.block_on(runner.now()).unwrap();
    let again = server.lock().unwrap().meetings.clone();
    assert_eq!(again.keys().collect::<Vec<_>>(), first.keys().collect::<Vec<_>>());
    assert_ne!(again.values().next().unwrap().1, first.values().next().unwrap().1);

    // Switched off by the person, turning the sync on again does not bring it back.
    runtime.block_on(runner.want_meetings(false)).unwrap();
    runtime.block_on(runner.turn_on(true)).unwrap();
    assert_eq!(runtime.block_on(runner.meetings_wanted()), Ok(Some(false)));
}

#[test]
fn a_plan_without_meetings_keeps_the_history_in_step() {
    let runtime = Runtime::new().unwrap();
    let (url, server) = start(&runtime, Server { plan_allows: true, ..Default::default() });
    let work = Computer::new(&url, "work-plus", 1);
    let runner = history::HistorySyncRunner::start(
        runtime.handle(),
        work.cloud.clone(),
        Arc::new(work.store.clone()),
        Some(Arc::new(work.store.clone())),
        |_| {},
    );
    let id = work.store.start_meeting().unwrap().unwrap();
    work.store.end_meeting(id).unwrap();
    runtime.block_on(runner.turn_on(true)).unwrap();
    assert_eq!(runtime.block_on(runner.now()), Ok(history::HistoryReport::default()));
    assert!(server.lock().unwrap().meetings.is_empty());
    let HistorySync::On(details) = runtime.block_on(runner.status()).unwrap() else { panic!("on") };
    assert_eq!(details.meetings.map(|meetings| meetings.allowed), Some(false));
    assert_eq!(runtime.block_on(runner.meetings_wanted()), Ok(None), "a later plan does not take them along unasked");
}
