//! Encoding a whole recording, on all cores at once.
//!
//! The book is cut into parts of about 45 seconds. Every part has an encoder of its own that starts a little earlier and
//! throws its first packets away: by then it is in the same state as an encoder that has worked from the beginning. All
//! encoders share one grid of packets, so the parts simply stand behind each other. The cuts lie in pauses.
//!
//! What makes a clean joint depends on the format:
//! - AAC-LC: neighbouring packets only overlap, a short run-up is enough.
//! - HE-AAC: the description of the upper half refers to the packet before, except in every tenth packet, which holds a
//!   complete one. The run-up is a multiple of ten.
//! - xHE-AAC: has start points made for this. The run-up ends exactly at one.

use std::path::Path;

use audioadapter_buffers::direct::InterleavedSlice;
use fdk::{AacEncoder, Encoder, HE_AAC_COMPLETE_EVERY, Loudness, Packet, Profile, Stream, XheEncoder};
use rubato::{Fft, FixedSync, Resampler};

use crate::error::{Error, Result};
use crate::level::{self, Levels};
use crate::mp4::{Codec, Track};
use crate::settings::Plan;
use crate::sound::{Format, Sound, SoundReader};
use crate::work::{Control, in_order};

/// Length of a part.
const PART_SECONDS: u32 = 45;
/// The cut may move this far to find a pause.
const SEARCH_SECONDS: f64 = 4.0;

/// A recording in a file.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub path: &'a Path,
    pub codec: &'a Codec,
    pub track: &'a Track,
    pub sound: &'a Sound,
}

impl<'a> Source<'a> {
    pub fn reader(&self) -> Result<SoundReader<'a>> {
        SoundReader::open(self.path, self.codec, self.track, self.sound)
    }
}

/// Measures the loudness of the recording as it will be with `channels` channels.
pub fn measure(source: Source, channels: u16, control: &Control) -> Result<Levels> {
    let rate = source.sound.sample_rate;
    let block = u64::from(rate / level::PER_SECOND).max(1);
    let part = block * u64::from(level::PER_SECOND) * 60;
    let parts = source.sound.length.div_ceil(part) as usize;
    let mut levels = Levels { channels, ..Levels::default() };
    let mut done = 0;
    in_order(
        parts,
        control,
        || source.reader(),
        |reader, index| {
            let start = part * index as u64;
            let count = part.min(source.sound.length - start);
            // half a second for the filter of the meter
            let run_up = if index == 0 { 0 } else { 5 };
            let piece = reader.read(start - run_up * block, (count + run_up * block) as usize)?;
            let pcm = mix(piece.samples, source.sound.channels, channels);
            Levels::measure(&pcm, rate, channels, run_up as usize)
        },
        |next| {
            levels.append(next);
            done += 1;
            (control.progress)(done as f32 / parts as f32);
            Ok(())
        },
    )?;
    Ok(levels)
}

/// Everything that is known before the first packet: the file can reserve the right place for its index.
pub struct Conversion<'a> {
    source: Source<'a>,
    plan: Plan,
    levels: Option<&'a Levels>,
    /// Change of volume in dB.
    gain: f32,
    pub stream: Stream,
    /// Length of the recording at the new sample rate.
    pub length: u64,
    /// Number of packets.
    pub packets: u32,
    run_up: u32,
    per_part: u32,
}

/// What came out besides the packets.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Packets of the original that could not be read and are silent now.
    pub damaged: u32,
}

impl<'a> Conversion<'a> {
    /// `levels` are needed for a change of volume and for xHE-AAC, which always carries the loudness.
    pub fn new(source: Source<'a>, plan: Plan, levels: Option<&'a Levels>) -> Result<Self> {
        let gain = match (plan.loudness, levels) {
            (Some(target), Some(levels)) => levels.gain_to(target),
            (Some(_), None) => return Err(Error::Settings("the loudness was not measured".into())),
            (None, _) => 0.0,
        };
        let length = source.sound.length as u128 * u128::from(plan.sample_rate);
        let length = length.div_ceil(u128::from(source.sound.sample_rate)) as u64;
        let mut conversion = Self {
            source,
            plan,
            levels,
            gain,
            stream: Stream { config: Vec::new(), sample_rate: 0, channels: 0, frame: 1, delay: 0 },
            length,
            packets: 0,
            run_up: 0,
            per_part: 0,
        };
        let (stream, start_point_every) = conversion.open(0, u64::MAX)?.describe();
        if stream.sample_rate != plan.sample_rate || stream.frame == 0 {
            return Err(Error::Settings(format!("{} Hz became {} Hz", plan.sample_rate, stream.sample_rate)));
        }
        let frame = u64::from(stream.frame);
        let packets = u32::try_from((length + u64::from(stream.delay)).div_ceil(frame));
        conversion.packets = packets.map_err(|_| Error::Settings("the recording is too long".into()))?;
        conversion.run_up = match plan.format {
            Format::XheAac => start_point_every,
            Format::HeAac | Format::HeAacV2 => 2 * HE_AAC_COMPLETE_EVERY,
            _ => 24,
        };
        conversion.per_part = (PART_SECONDS * stream.sample_rate / stream.frame).max(2 * conversion.run_up);
        conversion.stream = stream;
        Ok(conversion)
    }

    /// Players may only jump to certain packets.
    pub fn has_start_points(&self) -> bool {
        self.plan.format == Format::XheAac
    }

    /// An upper limit, for reserving space.
    pub fn most_start_points(&self) -> usize {
        if !self.has_start_points() {
            return 0;
        }
        let parts = self.packets.div_ceil(self.per_part) + 1;
        (self.packets / self.run_up.max(1) + 2 * parts) as usize
    }

    /// Estimated size of the sound.
    pub fn bytes(&self) -> u64 {
        self.plan.bytes(self.length as f64 / f64::from(self.plan.sample_rate))
    }

    /// Encodes everything. The packets arrive in order; exactly `self.packets` of them.
    pub fn run(&self, control: &Control, mut take: impl FnMut(Packet) -> Result<()>) -> Result<Outcome> {
        let parts = self.packets.div_ceil(self.per_part).max(1) as usize;
        let done = std::sync::atomic::AtomicU64::new(0);
        let advance = |samples: usize| {
            let samples = samples as u64;
            let sum = done.fetch_add(samples, std::sync::atomic::Ordering::Relaxed) + samples;
            (control.progress)((sum as f64 / self.length.max(1) as f64).min(1.0) as f32);
        };
        let mut outcome = Outcome::default();
        in_order(
            parts,
            control,
            || self.source.reader(),
            |reader, index| {
                let from = self.cut(reader, index)?;
                let to = self.cut(reader, index + 1)?;
                self.part(reader, from, to, control, &advance)
            },
            |(packets, damaged)| {
                outcome.damaged += damaged;
                packets.into_iter().try_for_each(&mut take)
            },
        )?;
        Ok(outcome)
    }

    /// The packets from `from` up to `to`, as if everything before had been encoded, too.
    pub fn part(
        &self,
        reader: &mut SoundReader,
        from: u32,
        to: u32,
        control: &Control,
        advance: &dyn Fn(usize),
    ) -> Result<(Vec<Packet>, u32)> {
        let frame = u64::from(self.stream.frame);
        // The first packets of an encoder are only right at the very beginning.
        let run_up = if from < self.run_up { from } else { self.run_up };
        let start = u64::from(from - run_up) * frame;
        let wanted = (run_up + to - from) as usize;
        let second = self.stream.sample_rate as usize * usize::from(self.plan.channels);
        let mut encoder = self.open(start, wanted as u64 * frame)?;
        let mut packets = Vec::with_capacity(wanted + 32);
        let mut position = start;
        let mut damaged = 0;
        // All that is needed at once: every further read has to start a decoder anew.
        let mut count = wanted as u64 * frame + u64::from(self.stream.sample_rate);
        while packets.len() < wanted && position < self.length {
            count = count.min(self.length - position);
            let (pcm, bad) = self.samples(reader, position, count as usize)?;
            damaged += bad;
            for piece in pcm.chunks(second) {
                control.check()?;
                encoder.get().encode(piece, &mut packets)?;
                if packets.len() >= wanted {
                    break;
                }
                advance(piece.len() / usize::from(self.plan.channels));
            }
            position += count;
            count = u64::from(self.stream.sample_rate);
        }
        if packets.len() < wanted {
            encoder.get().finish(&mut packets)?;
        }
        if packets.len() < wanted {
            return Err(Error::damaged("the encoder gave fewer packets than announced"));
        }
        packets.truncate(wanted);
        packets.drain(..run_up as usize);
        if self.plan.format == Format::XheAac && packets.first().is_some_and(|p| !p.sync) {
            return Err(Error::damaged("a part does not begin with a start point"));
        }
        Ok((packets, damaged))
    }

    /// The recording as the encoder gets it: `count` samples per channel from `start` on, at the new sample rate.
    pub fn samples(&self, reader: &mut SoundReader, start: u64, count: usize) -> Result<(Vec<f32>, u32)> {
        let sound = self.source.sound;
        let channels = usize::from(self.plan.channels);
        let margin = if self.gain == 0.0 { 0 } else { level::margin(self.plan.sample_rate) as u64 };
        let from = start.saturating_sub(margin);
        let length = (start - from) as usize + count + margin as usize;
        let (mut pcm, damaged) = if sound.sample_rate == self.plan.sample_rate {
            let piece = reader.read(from, length)?;
            (mix(piece.samples, sound.channels, self.plan.channels), piece.damaged)
        } else {
            self.resampled(reader, from, length)?
        };
        level::amplify(&mut pcm, self.plan.channels, self.plan.sample_rate, self.gain);
        pcm.drain(..(start - from) as usize * channels);
        pcm.truncate(count * channels);
        Ok((pcm, damaged))
    }

    /// Reads a little more on both sides, and starts where both clocks tick at the same moment: so all parts are sampled
    /// at the same points.
    fn resampled(&self, reader: &mut SoundReader, start: u64, count: usize) -> Result<(Vec<f32>, u32)> {
        let sound = self.source.sound;
        let (old, new) = (u64::from(sound.sample_rate), u64::from(self.plan.sample_rate));
        let common = gcd(old, new);
        let (old, new) = (old / common, new / common);
        let pad = 4096;
        let from = start.saturating_sub(pad) / new * new;
        let frames = ((start - from + count as u64 + pad) * old).div_ceil(new) as usize;
        let piece = reader.read(from / new * old, frames)?;
        let pcm = mix(piece.samples, sound.channels, self.plan.channels);
        let channels = usize::from(self.plan.channels);
        let mut out = resample(&pcm, self.plan.channels, sound.sample_rate, self.plan.sample_rate)?;
        out.drain(..((start - from) as usize * channels).min(out.len()));
        out.resize(count * channels, 0.0);
        Ok((out, piece.damaged))
    }

    /// Where the part with this number begins: near its place in the grid, in the quietest moment there.
    fn cut(&self, reader: &mut SoundReader, index: usize) -> Result<u32> {
        let middle = u64::from(self.per_part) * index as u64;
        if index == 0 || middle >= u64::from(self.packets) {
            return Ok(if index == 0 { 0 } else { self.packets });
        }
        let middle = middle as u32;
        let packet = f64::from(self.stream.frame) / f64::from(self.stream.sample_rate);
        let search = ((SEARCH_SECONDS / packet) as u32).min(self.per_part / 4);
        let first = middle - search;
        let count = (2 * search).min(self.packets - first).max(1);
        // two packets overlap around the time at which the later one begins
        let delay = f64::from(self.stream.delay) / f64::from(self.stream.sample_rate);
        let rate = f64::from(self.source.sound.sample_rate);
        let hop = (packet * rate) as usize;
        let start = ((f64::from(first) * packet - delay - packet).max(0.0) * rate) as u64;
        let piece = reader.read(start, hop * (count as usize + 1))?;
        let channels = usize::from(self.source.sound.channels);
        let energy: Vec<f32> =
            piece.samples.chunks(hop * channels).map(|c| c.iter().map(|s| s * s).sum()).collect();
        let quietest = (0..count)
            .min_by(|a, b| {
                let loudness = |i: u32| energy[i as usize] + energy[i as usize + 1];
                let distance = |i: u32| (first + i).abs_diff(middle);
                loudness(*a).total_cmp(&loudness(*b)).then(distance(*a).cmp(&distance(*b)))
            })
            .unwrap_or(search);
        Ok(first + quietest)
    }

    fn open(&self, start: u64, length: u64) -> Result<AnyEncoder> {
        let plan = &self.plan;
        let profile = match plan.format {
            Format::XheAac => {
                let levels =
                    self.levels.ok_or_else(|| Error::Settings("the loudness was not measured".into()))?;
                let loudness = self.loudness(levels).part(start, length);
                return Ok(AnyEncoder::Xhe(XheEncoder::new(plan.kbits * 1000, &loudness)?));
            }
            Format::HeAac => Profile::He,
            Format::HeAacV2 => Profile::HeV2,
            _ => Profile::Lc,
        };
        Ok(AnyEncoder::Aac(AacEncoder::new(profile, plan.sample_rate, plan.channels, plan.kbits * 1000)?))
    }

    /// The measured loudness after the change of volume.
    fn loudness(&self, levels: &Levels) -> Loudness {
        Loudness {
            integrated: levels.integrated() + self.gain,
            peak: (20.0 * levels.peak.max(1e-5).log10() + self.gain).min(0.0),
            range: levels.range(),
            channels: self.plan.channels,
            sample_rate: self.plan.sample_rate,
            curve: levels.curve.iter().map(|l| l + self.gain).collect(),
        }
    }
}

enum AnyEncoder {
    Aac(AacEncoder),
    Xhe(XheEncoder),
}

impl AnyEncoder {
    fn get(&mut self) -> &mut dyn Encoder {
        match self {
            Self::Aac(encoder) => encoder,
            Self::Xhe(encoder) => encoder,
        }
    }

    fn describe(&self) -> (Stream, u32) {
        match self {
            Self::Aac(encoder) => (encoder.stream().clone(), 1),
            Self::Xhe(encoder) => (encoder.stream().clone(), encoder.start_point_every()),
        }
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Changes the sample rate of a whole passage.
pub fn resample(pcm: &[f32], channels: u16, from: u32, to: u32) -> Result<Vec<f32>> {
    if from == to {
        return Ok(pcm.to_vec());
    }
    let failed =
        |e: &dyn std::fmt::Display| Error::Settings(format!("the sample rate cannot be changed: {e}"));
    let channels = usize::from(channels.max(1));
    let frames = pcm.len() / channels;
    let input = InterleavedSlice::new(pcm, channels, frames).map_err(|e| failed(&e))?;
    let mut resampler = Fft::<f32>::new(from as usize, to as usize, 1024, channels, FixedSync::Both)
        .map_err(|e| failed(&e))?;
    let mut out = resampler.process_all(&input, frames, None).map_err(|e| failed(&e))?.take_data();
    // the library may give one sample too many
    out.truncate((frames as u64 * u64::from(to)).div_ceil(u64::from(from)) as usize * channels);
    Ok(out)
}

/// Changes the number of channels. More than two are read in the order of WAV files: front left, front right, centre …
pub fn mix(pcm: Vec<f32>, from: u16, to: u16) -> Vec<f32> {
    if from == to {
        return pcm;
    }
    let frames = pcm.chunks_exact(usize::from(from).max(1));
    match (from, to) {
        (1, _) => pcm.iter().flat_map(|s| std::iter::repeat_n(*s, usize::from(to))).collect(),
        (2, _) => frames.map(|f| (f[0] + f[1]) * 0.5).collect(),
        _ => {
            const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
            let stereo = frames.map(|f| {
                let centre = f[2] * SIDE;
                // the bass channel (number 3 of 6 and more) is left out, as usual
                let behind = if from >= 6 { 4 } else { 3 };
                let left: f32 = f[behind..].iter().step_by(2).sum();
                let right: f32 = f[behind..].iter().skip(1).step_by(2).sum();
                let scale = 1.0 / (1.0 + 2.0 * SIDE);
                [(f[0] + centre + left * SIDE) * scale, (f[1] + centre + right * SIDE) * scale]
            });
            if to == 1 { stereo.map(|[l, r]| (l + r) * 0.5).collect() } else { stereo.flatten().collect() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing() {
        assert_eq!(mix(vec![0.5, -0.5, 1.0, 0.0], 2, 1), vec![0.0, 0.5]);
        assert_eq!(mix(vec![0.25, 0.5], 1, 2), vec![0.25, 0.25, 0.5, 0.5]);
        // a voice in the centre of 5.1 is the same on both sides and never too loud
        let voice = mix(vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0], 6, 2);
        assert_eq!(voice[0], voice[1]);
        let full = mix(vec![1.0; 6], 6, 2);
        assert!((full[0] - 1.0).abs() < 1e-6, "{full:?}");
    }
}
