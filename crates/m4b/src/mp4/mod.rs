//! Reading and writing the container.

pub mod build;
pub mod node;
pub mod track;

pub use node::{Kind, Layout, Node, Reader, read_layout};
pub use track::{Codec, Track};
