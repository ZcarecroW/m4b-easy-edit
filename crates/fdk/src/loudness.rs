//! Loudness of a recording as the xHE-AAC encoder wants it: totals plus one value for every 100 ms.
//!
//! The encoder has an exchange format for it (xhe-aac/README.md, KEY_AAC_LOUDNESS_DATA). It is used here to measure a
//! long book in parts on several cores and to give the encoder of each part its own stretch of the curve, but the totals
//! of the whole book: these end up in the stream, and they have to be the same everywhere.

use std::ffi::{c_int, c_void};

use crate::ffi::{self, LoudnessSetup};
use crate::{Error, xhe_encoder::check};

const HEADER: usize = 40;
/// Limits of the encoder (xHEAACEncLoudness.h).
const LOUDEST: f32 = 6.0;
const QUIETEST: f32 = -57.75;

#[derive(Debug, Clone, PartialEq)]
pub struct Loudness {
    /// Of the whole recording, in LUFS.
    pub integrated: f32,
    /// Highest sample in dBFS.
    pub peak: f32,
    /// Loudness range in LU.
    pub range: f32,
    pub channels: u16,
    pub sample_rate: u32,
    /// One value for every `block` samples.
    pub curve: Vec<f32>,
}

impl Loudness {
    /// Samples per channel that one value of the curve covers: 100 ms.
    pub fn block(sample_rate: u32) -> u32 {
        sample_rate / 10
    }

    /// The part of the curve for `length` samples from `start` on, with the totals of the whole recording.
    pub fn part(&self, start: u64, length: u64) -> Loudness {
        let block = u64::from(Self::block(self.sample_rate)).max(1);
        let from = ((start + block / 2) / block).min(self.curve.len() as u64) as usize;
        let to = (from as u64 + length.div_ceil(block)).min(self.curve.len() as u64) as usize;
        let mut curve = self.curve[from..to].to_vec();
        if curve.is_empty() {
            curve.push(QUIETEST);
        }
        Loudness { curve, ..self.clone_totals() }
    }

    fn clone_totals(&self) -> Loudness {
        Loudness { curve: Vec::new(), ..*self }
    }

    fn parse(data: &[u8]) -> Option<Loudness> {
        let word = |i: usize| -> Option<[u8; 4]> { data.get(i * 4..i * 4 + 4)?.try_into().ok() };
        let int = |i| Some(i32::from_ne_bytes(word(i)?));
        let float = |i| Some(f32::from_ne_bytes(word(i)?));
        let blocks = usize::try_from(int(8)?).ok()?;
        let curve = (0..blocks).map(|i| float(HEADER / 4 + i)).collect::<Option<Vec<f32>>>()?;
        Some(Loudness {
            integrated: float(1)?,
            peak: float(2)?,
            range: float(3)?,
            channels: u16::try_from(int(4)?).ok()?,
            sample_rate: u32::try_from(int(6)?).ok()?,
            curve,
        })
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(HEADER + self.curve.len() * 4 + 4);
        let mut int = |v: i32| data.extend(v.to_ne_bytes());
        int(0); // the whole programme, not only its speech
        int(self.integrated.clamp(QUIETEST, LOUDEST).to_bits() as i32);
        int(self.peak.min(0.0).to_bits() as i32);
        int(self.range.max(0.0).to_bits() as i32);
        int(i32::from(self.channels));
        int(Self::block(self.sample_rate) as i32);
        int(self.sample_rate as i32);
        int(0); // samples behind the last full block
        int(self.curve.len() as i32);
        int(1); // long enough: that is known, also when a part is short
        for value in &self.curve {
            data.extend(value.to_ne_bytes());
        }
        let sum = data.chunks(4).fold(0u32, |sum, w| sum ^ u32::from_be_bytes([w[0], w[1], w[2], w[3]]));
        data.extend(sum.to_ne_bytes());
        data
    }
}

/// Handle of the library's loudness measurement.
pub(crate) struct Handle(pub *mut c_void);

impl Handle {
    fn new(sample_rate: u32, channels: u16) -> Result<Self, Error> {
        let mut handle = std::ptr::null_mut();
        let setup =
            LoudnessSetup { sample_rate, channels: c_int::from(channels), length: 0, length_known: 0 };
        // SAFETY: the call writes the handle; it is freed in `drop`.
        check("Loudness_Open", unsafe { ffi::IIS_xHEAACEnc_Loudness_Open(&mut handle, setup) })?;
        Ok(Self(handle))
    }

    pub fn import(loudness: &Loudness) -> Result<Self, Error> {
        let handle = Self::new(loudness.sample_rate, loudness.channels)?;
        let data = loudness.to_bytes();
        // SAFETY: the library copies `data` during the call.
        check("Loudness_Import", unsafe {
            ffi::IIS_xHEAACEnc_Loudness_Import(handle.0, data.as_ptr(), data.len() as u32)
        })?;
        Ok(handle)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened in `new`, closed only here.
        unsafe { ffi::IIS_xHEAACEnc_Loudness_Delete(self.0) };
    }
}

pub struct LoudnessMeter {
    handle: Handle,
    channels: u16,
}

// One owner, no threads inside of the library.
unsafe impl Send for LoudnessMeter {}

impl LoudnessMeter {
    pub fn new(sample_rate: u32, channels: u16) -> Result<Self, Error> {
        Ok(Self { handle: Handle::new(sample_rate, channels)?, channels })
    }

    /// Interleaved samples. Give it large pieces: the library calculates its totals again after every call.
    pub fn measure(&mut self, pcm: &[f32]) -> Result<(), Error> {
        for piece in pcm.chunks(usize::from(self.channels) << 24) {
            // SAFETY: pointer and length belong together, the library only reads.
            check("Loudness_Measure", unsafe {
                ffi::IIS_xHEAACEnc_Loudness_Measure(self.handle.0, piece.as_ptr(), piece.len() as c_int)
            })?;
        }
        Ok(())
    }

    /// `None` when the recording is shorter than the library can judge (less than about a second).
    pub fn finish(self) -> Option<Loudness> {
        let mut data = std::ptr::null();
        let mut size = 0;
        // SAFETY: the library returns a buffer of its own that lives as long as the handle.
        let code = unsafe { ffi::IIS_xHEAACEnc_Loudness_Export(self.handle.0, &mut data, &mut size) };
        if check("Loudness_Export", code).is_err() || data.is_null() {
            return None;
        }
        // SAFETY: `size` bytes are readable at `data` until the handle is dropped at the end of this function.
        Loudness::parse(unsafe { std::slice::from_raw_parts(data, size as usize) })
    }
}
