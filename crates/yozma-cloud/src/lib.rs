//! The app's side of the backend. Nothing here holds a speech key: the backend keeps them. Clarion
//! has no short-lived tokens, so its socket passes through the backend, which never reads it.
//! For Gemini Live the backend hands out tokens and the audio goes straight to Google. The
//! fallback route passes audio through the backend as well, which forwards it and forgets it.

mod activity;
mod client;
mod credentials;
mod donate;
mod files;
pub mod history;
mod library;
mod login;
mod meetings;
mod news;
mod rewrite;
mod routes;
mod speech;
mod support;
mod usage;

pub use activity::{ActivityOutbox, DayCounts, flush_activity, report_activity_forever};
pub use client::{
    Access, Account, Announcement, Cloud, CloudConfig, CloudError, Entitlements, ErrorKind, Features, Identity, LoginCheck, Onboarded,
    PlanLimits, PlanUsage, Quota, Referral, ReferralDiscount, ReferralTrial, Subscription, Surface, WaitingDiscount, WaitlistPlace,
};
pub use credentials::{CredentialStore, MemoryCredentials};
pub use donate::{Donor, SizeLimit, Wanted};
pub use files::{FilePart, FilePartRequest, FileUsage};
pub use library::{LibrarySync, SyncReport, sync_library};
pub use login::{LoginProblem, Provider};
pub use meetings::{
    AnswerAcross, FoundLine, FoundMeeting, LookFor, MeetingAnswer, MeetingSummary, MeetingWords, QuestionAcross, SourceAcross,
    SummaryCorrection, SummaryPoint, SummaryStep, SummaryStyle, SummaryTopic, SummaryTurn,
};
pub use news::{News, NewsAction, NewsButton, NewsEvent, NewsKind, NewsLook, NewsOption};
pub use rewrite::CloudRewriter;
pub use routes::{BackendSpeech, backend_speech as backend_routes};
pub use speech::{CloudChunk, CloudFile, CloudSocket, CloudTokens};
pub use support::{Fault, FaultKind, SupportMessage, SupportPicture, SupportSide, SupportState};
pub use usage::{UnsentEvent, UsageOutbox, flush_usage, report_usage_forever};
