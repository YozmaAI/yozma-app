//! The short sounds at the start and end of a dictation, from the ones macOS ships with.

use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// It has started to listen.
    Start,
    /// It has stopped.
    Stop,
}

pub fn play(sound: Sound) {
    let file = match sound {
        Sound::Start => "/System/Library/Sounds/Tink.aiff",
        Sound::Stop => "/System/Library/Sounds/Pop.aiff",
    };
    let _ = Command::new("afplay").args(["-v", "0.4", file]).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}
