//! Writes what was dictated since a moment as JSON, for `tools/stt-eval/src/voice-report.ts`, which
//! cannot read sealed text. Opens the key from Windows, so it only works for the person dictating.
//!
//!     history_export <database> <since, ms from 1970> <output file>

use std::path::Path;
use yozma_app::{CredentialChoice, text_key};
use yozma_store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: history_export <database> <since ms> <output file>";
    let database = args.next().expect(usage);
    let since: u64 = args.next().expect(usage).parse().expect("since, in milliseconds");
    let output = args.next().expect(usage);

    let key = text_key(CredentialChoice::System).expect("no key for the history in Windows");
    let store = Store::open(Path::new(&database), Some(key)).expect("opening the database");
    let rows: Vec<serde_json::Value> = store
        .drafts_since(since)
        .expect("reading the database")
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "startedAt": row.started_at_ms,
                "state": row.state,
                "provider": row.provider,
                "errorCode": row.error_code,
                "releaseToTextMs": row.release_to_text_ms,
                "raw": row.raw,
            })
        })
        .collect();
    std::fs::write(&output, serde_json::to_vec(&rows).expect("writing JSON")).expect("writing the output file");
    println!("{} dictations written to {output}", rows.len());
}
