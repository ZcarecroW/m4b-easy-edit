//! What can go wrong, in words the interface can translate.

use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    /// Not an MP4 file at all, or one without audio.
    #[error("this is not an audiobook in M4B format: {0}")]
    NotAnAudiobook(&'static str),
    /// The file ends too early or contradicts itself.
    #[error("the file is damaged: {0}")]
    Damaged(String),
    /// Copy protection. The app does not touch it.
    #[error("the audio is copy-protected ({0})")]
    Protected(String),
    /// Readable, but nothing here can decode it.
    #[error("the audio format {0} cannot be converted")]
    UnknownFormat(String),
    #[error("{0}")]
    Encoder(#[from] fdk::Error),
    #[error("the details could not be written: {0}")]
    Tags(String),
    #[error("the picture cannot be used: {0}")]
    Picture(String),
    #[error("the settings do not fit together: {0}")]
    Settings(String),
    #[error("the file was changed by another program in the meantime")]
    Changed,
    /// The new file is not what it should be. The original is untouched.
    #[error("the new file did not pass its check: {0}")]
    Check(String),
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    pub fn damaged(what: impl Into<String>) -> Self {
        Self::Damaged(what.into())
    }
}
