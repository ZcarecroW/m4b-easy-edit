//! One error type for every command. It serializes as `{ kind, message }`, so the
//! frontend can branch on `kind` and show `message` (see `src/lib/ipc.ts`).

use std::io;

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[error(transparent)]
    Engine(#[from] m4b::Error),
    #[error(transparent)]
    Update(#[from] tauri_plugin_updater::Error),
    #[error("{0}")]
    InvalidInput(String),
    #[error("the sound output does not work: {0}")]
    Speaker(String),
}

/// Serialized shape of [`AppError`], exported to `src/bindings/AppErrorPayload.ts`.
#[derive(Serialize, TS)]
#[ts(export, export_to = "AppErrorPayload.ts")]
pub struct AppErrorPayload {
    pub kind: AppErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "AppErrorKind.ts")]
pub enum AppErrorKind {
    Io,
    NotFound,
    NoAccess,
    InUse,
    DiskFull,
    Tauri,
    InvalidInput,
    NotAnAudiobook,
    Damaged,
    Protected,
    UnknownFormat,
    Picture,
    /// The file on the disk is not the one that was opened.
    Changed,
    /// A new file did not pass its check. The original is untouched.
    Check,
    Encoder,
    Cancelled,
    Speaker,
    Update,
}

impl AppError {
    pub fn kind(&self) -> AppErrorKind {
        match self {
            Self::Io(e) => io_kind(e),
            Self::Tauri(_) => AppErrorKind::Tauri,
            Self::Update(_) => AppErrorKind::Update,
            Self::InvalidInput(_) => AppErrorKind::InvalidInput,
            Self::Speaker(_) => AppErrorKind::Speaker,
            Self::Engine(e) => match e {
                m4b::Error::Io(e) => io_kind(e),
                m4b::Error::NotAnAudiobook(_) => AppErrorKind::NotAnAudiobook,
                m4b::Error::Damaged(_) => AppErrorKind::Damaged,
                m4b::Error::Protected(_) => AppErrorKind::Protected,
                m4b::Error::UnknownFormat(_) => AppErrorKind::UnknownFormat,
                m4b::Error::Picture(_) => AppErrorKind::Picture,
                m4b::Error::Settings(_) => AppErrorKind::InvalidInput,
                m4b::Error::Changed => AppErrorKind::Changed,
                m4b::Error::Check(_) | m4b::Error::Tags(_) => AppErrorKind::Check,
                m4b::Error::Encoder(_) => AppErrorKind::Encoder,
                m4b::Error::Cancelled => AppErrorKind::Cancelled,
            },
        }
    }
}

fn io_kind(e: &io::Error) -> AppErrorKind {
    // Windows: "used by another process" has no ErrorKind of its own
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
        return AppErrorKind::InUse;
    }
    match e.kind() {
        io::ErrorKind::NotFound => AppErrorKind::NotFound,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => AppErrorKind::NoAccess,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => AppErrorKind::DiskFull,
        // reading behind the end: the file got shorter
        io::ErrorKind::UnexpectedEof => AppErrorKind::Damaged,
        _ => AppErrorKind::Io,
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        AppErrorPayload { kind: self.kind(), message: self.to_string() }.serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
