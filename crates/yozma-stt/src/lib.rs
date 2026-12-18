//! Speech providers. Clarion is reached through the backend, which holds its key and passes the
//! socket through without reading it. Gemini Live is reached directly on a short-lived token the
//! backend mints for real users. Minting them here from a key in the local `.env` is for
//! development only: the key is never compiled in and never displayed, and ordinary release
//! builds have no way to choose this.

mod chunked;
mod clarion;
mod env;
mod file;
mod live;
pub mod net;
mod protocol;
mod redact;
mod time;
mod tokens;

pub use chunked::DictationRouter;
pub use clarion::{ClarionConfig, ClarionRealtime, ConnectError, Socket, SocketFuture, SocketSource, connect_with_bearer};
pub use env::{EnvFile, find_env_file};
pub use file::{FileRoute, GeminiFile, LocalKeyFile, TranscribeFuture, WarmFuture};
pub use live::{GeminiLive, LiveConfig};
pub use protocol::{transcription_mode, wav_bytes};
pub use redact::redact;
pub use tokens::{LocalKeyTokens, MissingKey, Token, TokenFuture, TokenPool, TokenSource};

/// One small runtime for all provider traffic.
pub fn network_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("yozma-net")
        .enable_all()
        .build()
        .expect("building the network runtime")
}
