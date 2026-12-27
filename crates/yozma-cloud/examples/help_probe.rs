//! Help, the switches and fault reports against a real backend running here in fake mode:
//!     cargo run -p yozma-cloud --example help_probe -- http://127.0.0.1:8787

use base64::Engine as _;
use std::sync::Arc;
use yozma_cloud::{Cloud, CloudConfig, Fault, FaultKind, MemoryCredentials, Provider, SupportPicture, SupportSide};

#[tokio::main]
async fn main() {
    let base_url = std::env::args().nth(1).expect("the backend's address");
    let config = CloudConfig { base_url, app_version: "0.6.0".into() };
    let cloud = Cloud::new(config, Arc::new(MemoryCredentials::default())).unwrap();
    cloud.sign_in_fake(Provider::Google, &format!("yordam-{}", std::process::id())).await.unwrap();

    let account = cloud.account().await.unwrap();
    println!("flags {:?}, unread {}", account.flags, account.support.unread);
    assert!(account.flags.len() >= 7 && account.flags.values().all(|on| *on));
    assert!(cloud.support().await.unwrap().is_empty());

    let mut picture = vec![0xff, 0xd8, 0xff, 0xe0];
    picture.resize(300 * 1024, 7);
    let sent = SupportPicture { kind: "image/jpeg".into(), base64: base64::engine::general_purpose::STANDARD.encode(&picture) };
    cloud.write_to_support("Salom, ўзбекча ham böladi", Some("Yozma 0.6.0\nWindows 11"), Some(&sent)).await.unwrap();
    cloud.write_to_support("Rasmsiz", None, None).await.unwrap();
    let messages = cloud.support().await.unwrap();
    println!("{messages:?}");
    assert_eq!(messages.len(), 2);
    assert!(messages[0].picture && messages[0].from == SupportSide::Person && messages[0].text == "Salom, ўзбекча ham böladi");
    let back = cloud.support_picture(&messages[0].id).await.unwrap();
    assert_eq!(back, format!("data:image/jpeg;base64,{}", sent.base64), "it comes back as it went");
    cloud.support_seen().await.unwrap();

    let broken = SupportPicture { kind: "image/png".into(), base64: sent.base64.clone() };
    println!("a wrong picture: {:?}", cloud.write_to_support("a", None, Some(&broken)).await.unwrap_err().kind);

    let fault = |kind, place: &str| Fault { kind, place: place.into(), version: "0.6.0".into(), count: 2 };
    cloud
        .report_faults(&[
            fault(FaultKind::Crash, "crates/yozma-core/src/engine.rs:42"),
            fault(FaultKind::Page, "index-DHwAR1_b.js:1:2045"),
            fault(FaultKind::Update, "get"),
        ])
        .await
        .unwrap();
    println!("all good");
}
