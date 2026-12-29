//! Fraunhofer's codecs for audiobooks: AAC-LC, HE-AAC, HE-AAC v2 and xHE-AAC.
//!
//! Writing goes through the C and C++ encoders of fdk-aac 3.0.0 (`aac`, `xhe`). They only ever see samples this program
//! made itself. Reading goes through Fraunhofer's decoder in Rust (`decoder`), because files come from anywhere.

mod aac_encoder;
pub mod decoder;
mod ffi;
mod loudness;
mod xhe_encoder;

pub use aac_encoder::AacEncoder;
pub use loudness::{Loudness, LoudnessMeter};
pub use xhe_encoder::XheEncoder;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The encoder library refused a call. The name says which one, the code is the library's own.
    #[error("the encoder refused `{call}` (code {code:#x})")]
    Encoder { call: &'static str, code: i32 },
    #[error("the stream description of the file cannot be used: {0}")]
    Config(String),
    #[error("the audio data is damaged: {0}")]
    Data(String),
}

/// The three kinds of classic AAC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// AAC-LC: plays everywhere.
    Lc,
    /// HE-AAC: the upper half of the spectrum is described instead of stored.
    He,
    /// HE-AAC v2: additionally one channel plus a description of the stereo image. Needs stereo input.
    HeV2,
}

/// HE-AAC describes the upper half of the spectrum mostly by its change since the packet before. Only every tenth packet
/// holds a complete description, whatever the sample rate (measured: tests/roundtrip.rs).
pub const HE_AAC_COMPLETE_EVERY: u32 = 10;

/// What a file has to say about a stream so that players can use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    /// The AudioSpecificConfig, the "key" to the stream.
    pub config: Vec<u8>,
    pub sample_rate: u32,
    pub channels: u16,
    /// Samples per packet and channel.
    pub frame: u32,
    /// Samples at the start that come from the encoder and are not part of the recording.
    pub delay: u32,
}

/// One access unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub data: Vec<u8>,
    /// A player may start here.
    pub sync: bool,
}

/// Both encoders behave the same: samples in, packets out.
pub trait Encoder {
    fn stream(&self) -> &Stream;
    /// Interleaved samples between -1 and 1, any number of complete sample frames.
    fn encode(&mut self, pcm: &[f32], packets: &mut Vec<Packet>) -> Result<(), Error>;
    /// Writes what is still inside of the encoder.
    fn finish(&mut self, packets: &mut Vec<Packet>) -> Result<(), Error>;
}
