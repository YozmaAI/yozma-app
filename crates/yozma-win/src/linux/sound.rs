//! The short sounds at the start and end of a dictation, the same ones as on Windows (`tones`), handed
//! to whichever player the desktop has.

use super::system::{host_command, runtime_dir};
pub use crate::tones::Sound;
use crate::tones::bytes_of;
use std::process::Stdio;

/// PipeWire's, PulseAudio's and ALSA's own. Every desktop has one of them.
const PLAYERS: [&str; 3] = ["pw-play", "paplay", "aplay"];

/// Returns at once. Opening the sound device can be slow, and nobody may wait for that.
pub fn play(sound: Sound) {
    // A sound that cannot play is no reason to disturb a dictation, so failures go unnoticed.
    let _ = std::thread::Builder::new().name("yozma-cue".into()).spawn(move || {
        let file = runtime_dir().join(match sound {
            Sound::Start => "yozma-start.wav",
            Sound::Stop => "yozma-stop.wav",
        });
        if !file.exists() && std::fs::write(&file, bytes_of(sound)).is_err() {
            return;
        }
        for player in PLAYERS {
            let played = host_command(player).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            if played.is_ok() {
                return;
            }
        }
    });
}
