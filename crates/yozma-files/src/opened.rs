//! Audio files the system hands to Yozma: "Open with → Yozma", a double click on a voice message
//! saved from Telegram Desktop, or a file dropped on the program's icon. Windows starts a second
//! process with the path; that process passes it to the running app as one short message, the
//! same way `yozma://` links travel, and exits.
//!
//! A message starts with [`MESSAGE_PREFIX`], which no `yozma://` link can: a web page can make the
//! browser start Yozma with a link, but it can never make it open a file.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The file extensions Yozma reads. Others are tried too, by their content, when picked by hand.
pub const EXTENSIONS: [&str; 12] = ["mp3", "m4a", "aac", "mp4", "ogg", "oga", "opus", "webm", "flac", "wav", "aiff", "caf"];

/// What a message carrying a path starts with.
pub const MESSAGE_PREFIX: &str = "yozma-file:";

/// A whole path to a file whose name says it is audio Yozma reads. Whether it is there is asked
/// later, when it is read.
pub fn openable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|extension| EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension)))
}

/// The audio file among the program's arguments, if the system started it to open one. Switches
/// and links are not files.
pub fn file_in_args<I, S>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .map(|arg| PathBuf::from(arg.as_ref()))
        .filter(|arg| arg.to_str().is_none_or(|text| !text.starts_with('-') && !text.starts_with("yozma:")))
        .find(|path| openable(path))
}

/// The message that hands this path to the running app. None for a path that is not text.
pub fn message_for(path: &Path) -> Option<String> {
    openable(path).then(|| path.to_str().map(|path| format!("{MESSAGE_PREFIX}{path}"))).flatten()
}

/// The path a message hands over, when it is one of these messages and the path is one Yozma opens.
pub fn file_in_message(message: &str) -> Option<PathBuf> {
    let path = PathBuf::from(message.strip_prefix(MESSAGE_PREFIX)?);
    openable(&path).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn telegram_voice_messages_and_common_audio_open() {
        for name in ["audio_2026-12-19.ogg", "voice.OGA", "note.opus", "song.mp3", "memo.m4a", "call.wav"] {
            assert!(openable(&absolute(name)), "{name}");
        }
    }

    #[test]
    fn other_files_and_relative_paths_do_not() {
        assert!(!openable(&absolute("report.pdf")));
        assert!(!openable(&absolute("no-extension")));
        assert!(!openable(Path::new("voice.ogg")), "a relative path says nothing about where it is");
    }

    #[test]
    fn the_file_is_found_among_switches_and_links() {
        let voice = absolute("voice.ogg");
        let args = ["--hub".into(), "yozma://hub".into(), voice.clone().into_os_string()];
        assert_eq!(file_in_args(args), Some(voice));
        assert_eq!(file_in_args(["--hub", "yozma://auth/callback?code=x"]), None);
        assert_eq!(file_in_args(Vec::<String>::new()), None);
    }

    #[test]
    fn a_path_travels_whole_and_comes_back_the_same() {
        let voice = absolute("Telegram Desktop/audio_1@19-12-2026_10-00-00.ogg");
        let message = message_for(&voice).unwrap();
        assert!(message.starts_with(MESSAGE_PREFIX));
        assert_eq!(file_in_message(&message), Some(voice));
    }

    #[test]
    fn links_and_other_files_are_never_taken_for_a_file() {
        assert_eq!(file_in_message("yozma://hub"), None);
        assert_eq!(file_in_message("yozma://yozma-file:/tmp/voice.ogg"), None);
        assert_eq!(file_in_message(&format!("{MESSAGE_PREFIX}{}", absolute("secret.txt").display())), None);
        assert_eq!(file_in_message(&format!("{MESSAGE_PREFIX}voice.ogg")), None);
        assert_eq!(message_for(&absolute("secret.txt")), None);
    }
}
