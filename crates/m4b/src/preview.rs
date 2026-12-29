//! The same passage twice, as it is and as it would become, to compare by ear.

use fdk::decoder::Decoder;

use crate::convert::{Conversion, Source, resample};
use crate::error::Result;
use crate::work::Control;

/// Interleaved samples.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl Passage {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    /// For the sound card: always stereo, at its sample rate.
    pub fn for_playing(self, sample_rate: u32) -> Result<Self> {
        let samples = crate::convert::mix(self.samples, self.channels, 2);
        let samples = resample(&samples, 2, self.sample_rate, sample_rate)?;
        Ok(Self { sample_rate, channels: 2, samples })
    }
}

/// A stretch of the original.
pub fn original(source: Source, start_ms: u64, length_ms: u64) -> Result<Passage> {
    let (start, count) = stretch(start_ms, length_ms, source.sound.sample_rate, source.sound.length);
    let piece = source.reader()?.read(start, count)?;
    Ok(Passage {
        sample_rate: source.sound.sample_rate,
        channels: source.sound.channels,
        samples: piece.samples,
    })
}

/// The same stretch after the conversion: really encoded and decoded again.
pub fn converted(
    source: Source,
    conversion: &Conversion,
    start_ms: u64,
    length_ms: u64,
    control: &Control,
) -> Result<Passage> {
    let stream = &conversion.stream;
    let (start, count) = stretch(start_ms, length_ms, stream.sample_rate, conversion.length);
    let frame = u64::from(stream.frame);
    let begin = start + u64::from(stream.delay);
    // Decoders need a run-up, and their own delay has to come out at the end.
    let first = u32::try_from(begin / frame).unwrap_or(u32::MAX).saturating_sub(12);
    let last = u32::try_from((begin + count as u64) / frame).unwrap_or(u32::MAX).saturating_add(4);
    let last = last.min(conversion.packets);
    let (packets, _) = conversion.part(&mut source.reader()?, first, last, control, &|_| {})?;

    let mut decoder = Decoder::new(&stream.config)?;
    let mut samples = Vec::new();
    let mut delay = 0;
    let channels = usize::from(stream.channels);
    for packet in &packets {
        let (decoded, format) = decoder.decode(&packet.data)?;
        delay = u64::from(format.delay);
        if usize::from(format.channels) == channels {
            samples.extend_from_slice(decoded);
        } else {
            // HE-AAC v2 shows its stereo image only after a few packets
            samples.extend(decoded.iter().flat_map(|s| std::iter::repeat_n(*s, channels)));
        }
    }
    let skip = begin + delay - u64::from(first) * frame;
    while (samples.len() / channels) < skip as usize + count {
        match decoder.drain() {
            Ok(rest) if !rest.is_empty() => samples.extend_from_slice(rest),
            _ => break,
        }
    }
    samples.drain(..(skip as usize * channels).min(samples.len()));
    samples.resize(count * channels, 0.0);
    Ok(Passage { sample_rate: stream.sample_rate, channels: stream.channels, samples })
}

/// In samples, inside of the recording.
fn stretch(start_ms: u64, length_ms: u64, sample_rate: u32, length: u64) -> (u64, usize) {
    let samples = |ms: u64| ms * u64::from(sample_rate) / 1000;
    let count = samples(length_ms).min(length);
    let start = samples(start_ms).min(length - count);
    (start, count as usize)
}
