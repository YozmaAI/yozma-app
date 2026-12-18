//! Everything that reaches a log goes through here first. A library error can quote the URL
//! it was given, and our WebSocket URL carries the token.

const MAX_DETAIL: usize = 200;
const CREDENTIAL_MARKERS: [&str; 4] = ["access_token=", "key=", "auth_tokens/", "AIza"];

pub fn redact(message: &str) -> String {
    let mut out = message.to_string();
    for marker in CREDENTIAL_MARKERS {
        let mut from = 0;
        while let Some(found) = out[from..].find(marker) {
            let start = from + found + marker.len();
            let end = out[start..]
                .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | '%')))
                .map_or(out.len(), |offset| start + offset);
            out.replace_range(start..end, "***");
            from = start + 3;
        }
    }
    if out.chars().count() > MAX_DETAIL {
        out = out.chars().take(MAX_DETAIL).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_removed_wherever_they_appear() {
        let cleaned = redact("URL wss://x/ws?access_token=auth_tokens/abc-123.def failed");
        assert!(!cleaned.contains("abc-123"), "{cleaned}");
        assert!(cleaned.ends_with("failed"));
        assert!(!redact("https://x?key=AIzaSyABC_def&y=1").contains("SyABC"));
        assert!(!redact("bad key AIzaSyXYZ here").contains("SyXYZ"));
    }

    #[test]
    fn ordinary_messages_are_left_alone() {
        assert_eq!(redact("connection reset by peer"), "connection reset by peer");
    }

    #[test]
    fn long_messages_are_shortened_on_a_character_boundary() {
        let cleaned = redact(&"ў".repeat(500));
        assert_eq!(cleaned.chars().count(), MAX_DETAIL);
    }
}
