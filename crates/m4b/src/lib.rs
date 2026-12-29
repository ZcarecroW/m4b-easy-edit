//! Engine of M4B Easy Edit: reads audiobooks, converts their sound and writes them again. No window, no Tauri.

pub mod book;
pub mod chapters;
pub mod convert;
pub mod cover;
pub mod error;
pub mod level;
pub mod mp4;
pub mod preview;
pub mod save;
pub mod settings;
pub mod sound;
pub mod tags;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod work;

pub use book::Book;
pub use chapters::Chapter;
pub use error::{Error, Result};
pub use tags::{Cover, Details};
