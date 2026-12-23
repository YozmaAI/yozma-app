//! Links: the one to join a meeting, wherever its calendar has put it, and the one to the calendar.
//! Which services count, and by what in the address, follows OpenWhispr (MIT, see NOTICE.md), with
//! those used in this region added.

/// Longer than any service makes them.
const LONGEST: usize = 2_000;
const HTTPS: &str = "https://";

/// Whether the host is this one or, truly, a part of it.
fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

/// Whether the path begins with one of these and goes on.
fn leads(path: &str, beginnings: &[&str]) -> bool {
    beginnings.iter().any(|beginning| path.strip_prefix(beginning).is_some_and(|rest| !rest.is_empty()))
}

fn joins(host: &str, path: &str) -> bool {
    match host {
        "meet.google.com" | "chime.aws" => leads(path, &["/"]),
        "teams.microsoft.com" => leads(path, &["/l/meetup-join/", "/meet/"]),
        "teams.live.com" => leads(path, &["/meet/"]),
        "telemost.yandex.ru" => leads(path, &["/j/"]),
        "t.me" => leads(path, &["/call/"]),
        // Invitations link to it too, for those who cannot join.
        "help.webex.com" => false,
        _ if within(host, "zoom.us") => leads(path, &["/j/", "/w/", "/my/"]),
        _ => ["webex.com", "ktalk.ru"].iter().any(|domain| within(host, domain)) && leads(path, &["/"]),
    }
}

/// The address the text begins with, without what only stands next to it.
fn address(text: &str) -> &str {
    let legal = |ch: char| ch.is_ascii_graphic() && !matches!(ch, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}');
    let mut end = text.find(|ch| !legal(ch)).unwrap_or(text.len());
    for entity in ["&lt;", "&gt;", "&quot;", "&nbsp;", "&#"] {
        end = text[..end].find(entity).unwrap_or(end);
    }
    // One inside another address ends where the next part of that one begins.
    if let Some(and) = text[..end].find('&').filter(|&and| !text[..and].contains('?')) {
        end = and;
    }
    text[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'', '*'])
}

/// The first link to join a meeting in a text, which may be HTML.
pub fn join(text: &str) -> Option<String> {
    let text = text.replace("&amp;", "&");
    // The same length, so what is found in it is there in the text as well.
    let lower = text.to_ascii_lowercase();
    lower.match_indices(HTTPS).find_map(|(at, _)| {
        let rest = address(&text[at + HTTPS.len()..]);
        let (host, path) = rest.split_at(rest.find(['/', '?', '#'])?);
        let (host, path_lower) = (host.to_ascii_lowercase(), path.to_ascii_lowercase());
        (rest.len() <= LONGEST && joins(&host, &path_lower)).then(|| format!("{HTTPS}{host}{path}"))
    })
}

/// The address to ask: `webcal://` becomes `https://`, spaces around go. None unless it is https
/// with a host and no user:password@.
pub fn link(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let (scheme, rest) = typed.split_once("://")?;
    if !["https", "webcal"].iter().any(|known| scheme.eq_ignore_ascii_case(known)) {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let named = host.chars().next().is_some_and(char::is_alphanumeric) || host.starts_with('[');
    let broken = rest.contains(|ch: char| ch.is_whitespace() || ch.is_control() || ch == '\\') || host.contains('@');
    (named && !broken).then(|| format!("{HTTPS}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_of_every_service_are_found() {
        for url in [
            "https://zoom.us/j/81234567890?pwd=aBc.1",
            "https://us02web.zoom.us/w/81234567890",
            "https://zoom.us/my/nodira",
            "https://meet.google.com/abc-defg-hij",
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%22Tid%22%3a%221%22%7d",
            "https://teams.microsoft.com/meet/2345678?p=Xy",
            "https://teams.live.com/meet/93456",
            "https://firma.webex.com/meet/nodira",
            "https://chime.aws/1234567890",
            "https://telemost.yandex.ru/j/12345678901234",
            "https://firma.ktalk.ru/abc123",
            "https://t.me/call/AbC-123_x",
        ] {
            assert_eq!(join(url).as_deref(), Some(url));
            assert_eq!(join(&format!("Kirish: ({url}).")).as_deref(), Some(url));
        }
    }

    #[test]
    fn other_links_are_not_for_joining() {
        for text in [
            "",
            "https://",
            "https://evilzoom.us/j/1",
            "https://zoom.us.evil.com/j/1",
            "https://zoom.us@evil.com/j/1",
            "https://evil.com\\@zoom.us/j/1",
            "https://zoom.us:8443/j/1",
            "http://zoom.us/j/1",
            "https://zoom.us/j/",
            "https://zoom.us/pricing",
            "https://meet.google.com/",
            "https://notmeet.google.com.uz/abc",
            "https://sub.meet.google.com/abc",
            "https://teams.microsoft.com/l/channel/1",
            "https://help.webex.com/article",
            "https://t.me/nodira",
        ] {
            assert_eq!(join(text), None, "{text}");
        }
    }

    #[test]
    fn a_link_is_found_in_html_and_among_others() {
        let html = r#"<p>Savol: https://example.com/a?b=1</p><a href="https://us05web.zoom.us/j/7?pwd=x&amp;from=y">Kirish</a>"#;
        assert_eq!(join(html).as_deref(), Some("https://us05web.zoom.us/j/7?pwd=x&from=y"));
        let through = "https://www.google.com/url?q=https://zoom.us/j/7&amp;sa=D&amp;source=calendar";
        assert_eq!(join(through).as_deref(), Some("https://zoom.us/j/7"));
        assert_eq!(join("Кириш:HTTPS://Zoom.US/j/7&nbsp;ёки").as_deref(), Some("https://zoom.us/j/7"));
        assert_eq!(join("<https://meet.google.com/abc>учрашув").as_deref(), Some("https://meet.google.com/abc"));
    }

    #[test]
    fn a_calendar_link_is_https_and_nothing_else() {
        let google = "https://calendar.google.com/calendar/ical/nodira%40example.com/private-1a2b/basic.ics";
        assert_eq!(link(&format!("  {google}\n")).as_deref(), Some(google));
        assert_eq!(link("webcal://example.com/a@b.ics").as_deref(), Some("https://example.com/a@b.ics"));
        assert_eq!(link("WebCal://example.com:8443/a").as_deref(), Some("https://example.com:8443/a"));
        for typed in [
            "",
            "example.com/a.ics",
            "http://example.com/a.ics",
            "file:///C:/a.ics",
            "https://",
            "https:///a.ics",
            "https://:443/a.ics",
            "https://nodira:parol@example.com/a.ics",
            "https://example.com\\@evil.com/a.ics",
            "https://example.com/a b.ics",
            "https://example.com/a.ics\nhttps://example.com/b.ics",
        ] {
            assert_eq!(link(typed), None, "{typed:?}");
        }
    }
}
