//! Plays the short sounds at the start and end of a dictation (`tones`).

pub use crate::tones::Sound;
use crate::tones::bytes_of;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
use windows::core::PCWSTR;

/// Returns at once. Opening the sound device can be slow, and nobody may wait for that.
pub fn play(sound: Sound) {
    // A sound that cannot play is no reason to disturb a dictation, so failures go unnoticed.
    let _ = std::thread::Builder::new().name("yozma-cue".into()).spawn(move || {
        let bytes = bytes_of(sound);
        // SAFETY: `bytes` is a complete WAV image in a static, alive for the whole synchronous call.
        unsafe {
            let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT | SND_SYNC);
        }
    });
}
