//! Runs STT results through Yozma's text layer, to measure what the layer is worth:
//!
//!     cargo run -p yozma-text --example normalize_results -- in.jsonl out.jsonl
//!
//! Reads and writes the JSON lines produced by tools/stt-eval. Each hypothesis is replaced
//! by its normalised form and the provider name gets a `+yozma` suffix.

use serde_json::{Value, json};
use std::fs;
use yozma_text::{Options, normalize_transcript};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("Usage: normalize_results <in.jsonl> <out.jsonl>");
        std::process::exit(2);
    };

    let raw = fs::read_to_string(&input).expect("reading the results file");
    let mut lines = Vec::new();
    let mut ambiguous = 0;
    for line in raw.lines().filter(|line| !line.trim().is_empty()) {
        let mut row: Value = serde_json::from_str(line).expect("each line is JSON");
        let hypothesis = row["hypothesis"].as_str().unwrap_or_default().to_string();
        let normalized = normalize_transcript(&hypothesis, Options::default());
        ambiguous += usize::from(normalized.ambiguous);
        row["hypothesis"] = json!(normalized.text);
        let provider = row["provider"].as_str().unwrap_or_default().to_string();
        row["provider"] = json!(format!("{provider}+yozma"));
        lines.push(row.to_string());
    }
    fs::write(&output, lines.join("\n") + "\n").expect("writing the output file");
    println!("{} clips, {ambiguous} flagged ambiguous", lines.len());
}
