//! One-off helper for the move to the 2026 alphabet: rewrites the string values of a string table
//! (`"key": "value",` lines) from the 1995 Latin spelling into the new alphabet.
//!
//! cargo run -p yozma-text --example convert_strings -- <file> <first line> <last line>
//! cargo run -p yozma-text --example convert_strings -- --stdin
//!
//! Keys, `{placeholders}` and a few product names are left alone. A report of every changed word
//! goes to stderr so that the result can be read through before it is committed.

use std::collections::BTreeSet;
use yozma_text::legacy_to_new_latin;

/// Product, key and brand words that look Uzbek to the converter but are not.
const KEEP: &[&str] = &[
    "Chrome",
    "Chromium",
    "Shift",
    "Chat",
    "ChatGPT",
    "Shortcut",
    "Show",
    "Share",
    "Check",
    "Checkout",
    "Cash",
    "Cheque",
    "Channel",
    "Change",
    "Charge",
    "Chart",
    "Flash",
    "Flutter",
    "Push",
    "Cloudflare",
];

fn protect(value: &str) -> (String, Vec<String>) {
    let mut kept = Vec::new();
    let mut out = String::new();
    let mut rest = value;
    // `{placeholders}`, `<tags>` and `[[pieces kept as they are]]`.
    while let Some(start) = rest.find(['{', '<', '[']) {
        let (open, close) = match rest[start..].chars().next() {
            Some('{') => ("{", "}"),
            Some('<') => ("<", ">"),
            _ if rest[start..].starts_with("[[") => ("[[", "]]"),
            _ => {
                out.push_str(&rest[..start + 1]);
                rest = &rest[start + 1..];
                continue;
            }
        };
        let Some(end) = rest[start + open.len()..].find(close) else { break };
        let end = start + open.len() + end + close.len();
        out.push_str(&rest[..start]);
        out.push_str(&format!("\u{E000}{}\u{E001}", kept.len()));
        kept.push(rest[start..end].to_string());
        rest = &rest[end..];
    }
    out.push_str(rest);
    (out, kept)
}

fn convert_value(value: &str) -> String {
    let (mut text, kept) = protect(value);
    let mut brands = Vec::new();
    for word in KEEP {
        while let Some(at) = text.find(word) {
            text.replace_range(at..at + word.len(), &format!("\u{E002}{}\u{E003}", brands.len()));
            brands.push(*word);
        }
    }
    let mut text = legacy_to_new_latin(&text);
    for (index, word) in brands.iter().enumerate() {
        text = text.replace(&format!("\u{E002}{index}\u{E003}"), word);
    }
    for (index, original) in kept.iter().enumerate() {
        text = text.replace(&format!("\u{E000}{index}\u{E001}"), original);
    }
    text
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--stdin`: each input line is one string value; prints the converted lines. For scripts
    // that pick the strings out of other kinds of files (Rust, Kotlin, Astro).
    if args.first().map(String::as_str) == Some("--stdin") {
        use std::io::BufRead;
        for line in std::io::stdin().lock().lines() {
            println!("{}", convert_value(&line.unwrap()));
        }
        return;
    }
    let [path, first, last] = &args[..] else { panic!("usage: <file> <first line> <last line>") };
    let (first, last): (usize, usize) = (first.parse().unwrap(), last.parse().unwrap());
    let source = std::fs::read_to_string(path).unwrap();
    let mut changed = BTreeSet::new();
    let mut out = String::with_capacity(source.len());
    for (index, line) in source.split_inclusive('\n').enumerate() {
        let number = index + 1;
        if number < first || number > last {
            out.push_str(line);
            continue;
        }
        // `  "key": "value",`  or a continuation line holding only a string.
        let trimmed = line.trim_start();
        let value_start = if let Some(rest) = trimmed.strip_prefix('"') {
            match line.find("\": \"") {
                Some(at) => Some(at + 4),
                None if !rest.contains("\": ") => line.find('"').map(|at| at + 1),
                None => None,
            }
        } else {
            None
        };
        let Some(start) = value_start else {
            out.push_str(line);
            continue;
        };
        let body_end = line.trim_end().trim_end_matches(',').len();
        if body_end <= start || !line[..body_end].ends_with('"') {
            out.push_str(line);
            continue;
        }
        let value = &line[start..body_end - 1];
        let converted = convert_value(value);
        for (old, new) in value.split_whitespace().zip(converted.split_whitespace()) {
            if old != new {
                changed.insert(format!("{old} -> {new}"));
            }
        }
        out.push_str(&line[..start]);
        out.push_str(&converted);
        out.push_str(&line[body_end - 1..]);
    }
    std::fs::write(path, out).unwrap();
    for entry in changed {
        eprintln!("{entry}");
    }
}
