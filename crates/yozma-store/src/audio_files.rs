//! Each dictation's audio, one file per session next to the database: `audio/<session id>.yza`.
//! Compressed by the engine (IMA ADPCM) and sealed here with the history's own key, tied to its
//! session, so a file renamed onto another session does not open. A file lives exactly as long as
//! its row: whatever removes rows calls `sweep` afterwards.

use crate::seal::Sealer;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

const EXTENSION: &str = "yza";
const KIND: &str = "audio";

pub(crate) fn file_for(dir: &Path, session_id: &str) -> Option<PathBuf> {
    // Session ids are UUIDs. Anything else is not turned into a path.
    let safe = !session_id.is_empty() && session_id.len() <= 64 && session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    safe.then(|| dir.join(format!("{session_id}.{EXTENSION}")))
}

/// Written beside the final name and then renamed, so a crash never leaves half a file.
pub(crate) fn write(dir: &Path, sealer: &Sealer, session_id: &str, compressed: &[u8]) -> std::io::Result<()> {
    let Some(path) = file_for(dir, session_id) else { return Ok(()) };
    std::fs::create_dir_all(dir)?;
    let sealed = sealer.seal_bytes(compressed, session_id, KIND);
    let partial = path.with_extension("part");
    std::fs::write(&partial, sealed)?;
    std::fs::rename(&partial, &path)
}

/// The compressed audio, or `None` if there is none or it does not open.
pub(crate) fn read(dir: &Path, sealer: &Sealer, session_id: &str) -> Option<Vec<u8>> {
    let sealed = std::fs::read(file_for(dir, session_id)?).ok()?;
    sealer.open_bytes(&sealed, session_id, KIND)
}

pub(crate) fn exists(dir: &Path, session_id: &str) -> bool {
    file_for(dir, session_id).is_some_and(|path| path.is_file())
}

pub(crate) fn remove(dir: &Path, session_id: &str) {
    if let Some(path) = file_for(dir, session_id) {
        let _ = std::fs::remove_file(path);
    }
}

/// Removes every file whose session is gone, and stray halves of interrupted writes.
pub(crate) fn sweep(dir: &Path, connection: &Connection) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let extension = path.extension().and_then(|extension| extension.to_str());
        // Only our own files: anything else in the folder is never touched.
        let keep = match (extension, path.file_stem().and_then(|stem| stem.to_str())) {
            (Some(EXTENSION), Some(id)) => connection
                .query_row("SELECT 1 FROM dictation_session WHERE id = ?1", params![id], |_| Ok(()))
                .optional()
                .ok()
                .flatten()
                .is_some(),
            (Some("part"), _) => false,
            _ => true,
        };
        if !keep && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Every audio file, for when keeping audio is switched off or the history is cleared.
pub(crate) fn remove_all(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if matches!(path.extension().and_then(|extension| extension.to_str()), Some(EXTENSION | "part")) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}
