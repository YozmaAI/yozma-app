//! What goes with a message to us when the person agrees: the version, the system and the last things
//! that went wrong. Log lines never carry what was said; what could name the person is taken out too.

use std::path::Path;

const LINES: usize = 40;
const LONGEST_LINE: usize = 220;

/// Read by the person before it goes, so it is plain text.
pub(crate) fn details(data_dir: &Path, locale: &str) -> String {
    let log = std::fs::read(data_dir.join("logs").join("yozma.log")).unwrap_or_default();
    let mut text = format!("Yozma {}\n{}\n{locale}\n", crate::APP_VERSION, yozma_win::system::name_and_version());
    #[cfg(target_os = "macos")]
    text.push_str(&format!("microphone: {:?}, typing: {:?}\n", crate::mic_permission(), yozma_win::system::typing()));
    for line in troubles(&String::from_utf8_lossy(&log), &home_names()) {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// The last warnings and errors, without names, addresses and links.
fn troubles(log: &str, home: &[String]) -> Vec<String> {
    let bad = |line: &&str| line.split(' ').nth(1).is_some_and(|level| level == "WARN" || level == "ERROR");
    let mut last: Vec<String> = log.lines().rev().filter(bad).take(LINES).map(|line| without_names(line, home)).collect();
    last.reverse();
    last
}

/// How this person is called on this computer: it is in the path of nearly every file.
fn home_names() -> Vec<String> {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let name = Path::new(&home).file_name().map(|name| name.to_string_lossy().into_owned());
    [Some(home), name].into_iter().flatten().filter(|part| part.chars().count() > 2).collect()
}

fn without_names(line: &str, home: &[String]) -> String {
    let mut line = line.to_string();
    for part in home {
        line = line.replace(part.as_str(), "~");
    }
    let words: Vec<&str> = line
        .split(' ')
        .map(|word| match word {
            link if link.contains("://") => "<link>",
            address if address.contains('@') => "<address>",
            plain => plain,
        })
        .collect();
    words.join(" ").chars().take(LONGEST_LINE).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_went_wrong_goes_and_without_names() {
        let log = "1 INFO yozma: started\n\
                   2 WARN yozma::a: could not read C:\\Users\\Zarina\\AppData\\x.db: denied\n\
                   3 ERROR yozma::b: error sending request for url (https://api.yozma.app/v1/me?code=1) to zarina@example.com\n\
                   torn line\n";
        let home = ["C:\\Users\\Zarina".to_string(), "Zarina".to_string()];
        assert_eq!(
            troubles(log, &home),
            [
                "2 WARN yozma::a: could not read ~\\AppData\\x.db: denied",
                "3 ERROR yozma::b: error sending request for url <link> to <address>"
            ]
        );
    }

    #[test]
    fn a_long_log_gives_its_end() {
        let log: String = (0..500).map(|number| format!("{number} WARN a: {}\n", "x".repeat(400))).collect();
        let lines = troubles(&log, &[]);
        assert_eq!(lines.len(), LINES);
        assert!(lines[LINES - 1].starts_with("499 ") && lines.iter().all(|line| line.chars().count() <= LONGEST_LINE));
    }
}
