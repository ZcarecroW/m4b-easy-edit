//! From packets to samples: any part of a recording, exact to the sample.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use fdk::decoder::Kind;
use symphonia_core::codecs::audio::well_known::{CODEC_ID_ALAC, CODEC_ID_FLAC, CODEC_ID_MP3};
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::packet::PacketRef;
use symphonia_core::units::{Duration, Timestamp};

use crate::error::{Error, Result};
use crate::mp4::{Codec, Track};

/// The formats that can be read, and the first four of them also written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    AacLc,
    HeAac,
    HeAacV2,
    XheAac,
    Alac,
    Flac,
    Mp3,
}

/// The recording in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub format: Format,
    pub sample_rate: u32,
    pub channels: u16,
    /// Samples per channel.
    pub length: u64,
    /// Samples per packet and channel.
    frame: u32,
    /// Samples the decoder gives before the recording begins.
    skip: u64,
}

impl Sound {
    pub fn seconds(&self) -> f64 {
        self.length as f64 / f64::from(self.sample_rate)
    }
}

/// Properties of one decoded packet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    format: Format,
    sample_rate: u32,
    channels: u16,
    frame: u32,
    delay: u32,
}

enum Decoder {
    Aac(Box<fdk::decoder::Decoder>),
    Other(Box<dyn AudioDecoder>, Format),
}

impl Decoder {
    fn new(codec: &Codec, track: &Track) -> Result<Self> {
        let unusable = |e: symphonia_core::errors::Error| Error::damaged(e.to_string());
        let options = AudioDecoderOptions::default();
        let mut parameters = AudioCodecParameters::new();
        parameters.with_sample_rate(track.timescale);
        Ok(match codec {
            Codec::Aac(config) => {
                let decoder = guarded(|| fdk::decoder::Decoder::new(config))
                    .ok_or_else(|| Error::damaged("the description of the sound makes no sense"))?
                    .map_err(|e| Error::damaged(e.to_string()))?;
                Self::Aac(Box::new(decoder))
            }
            Codec::Alac(cookie) => {
                parameters.for_codec(CODEC_ID_ALAC).with_extra_data(cookie.clone().into());
                let decoder = symphonia_codec_alac::AlacDecoder::try_new(&parameters, &options);
                Self::Other(Box::new(decoder.map_err(unusable)?), Format::Alac)
            }
            Codec::Flac(info) => {
                parameters.for_codec(CODEC_ID_FLAC).with_extra_data(info.clone().into());
                let decoder = symphonia_bundle_flac::FlacDecoder::try_new(&parameters, &options);
                Self::Other(Box::new(decoder.map_err(unusable)?), Format::Flac)
            }
            Codec::Mp3 => {
                parameters.for_codec(CODEC_ID_MP3);
                let decoder = symphonia_bundle_mp3::MpaDecoder::try_new(&parameters, &options);
                Self::Other(Box::new(decoder.map_err(unusable)?), Format::Mp3)
            }
            Codec::Other(name) => return Err(Error::UnknownFormat(name.clone())),
            Codec::Protected(name) => return Err(Error::Protected(name.clone())),
        })
    }

    /// Interleaved samples into `out`. `None`: this packet is damaged.
    fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Option<Shape> {
        out.clear();
        guarded(|| match self {
            Self::Aac(decoder) => {
                let (samples, format) = decoder.decode(packet).ok()?;
                out.extend_from_slice(samples);
                Some(Shape {
                    format: match format.kind {
                        Kind::Lc => Format::AacLc,
                        Kind::He => Format::HeAac,
                        Kind::HeV2 => Format::HeAacV2,
                        Kind::Xhe => Format::XheAac,
                    },
                    sample_rate: format.sample_rate,
                    channels: format.channels,
                    frame: format.frame,
                    delay: format.delay,
                })
            }
            Self::Other(decoder, format) => {
                let packet = PacketRef::new(0, Timestamp::ZERO, Duration::ZERO, packet);
                let buffer = decoder.decode_ref(&packet).ok()?;
                buffer.copy_to_vec_interleaved(out);
                Some(Shape {
                    format: *format,
                    sample_rate: buffer.spec().rate(),
                    channels: buffer.spec().channels().count() as u16,
                    frame: buffer.frames() as u32,
                    delay: 0,
                })
            }
        })
        .flatten()
    }

    /// What is still inside of the decoder after the last packet.
    fn drain(&mut self, out: &mut Vec<f32>) -> bool {
        out.clear();
        let Self::Aac(decoder) = self else {
            return false;
        };
        guarded(|| {
            decoder.drain().is_ok_and(|samples| {
                out.extend_from_slice(samples);
                !samples.is_empty()
            })
        })
        .unwrap_or(false)
    }
}

/// A few damaged packets become silence. More than one in twenty is not a scratch any more: then the job ends.
const MOST_DAMAGED: u64 = 20;

/// Damaged data can make a foreign library panic. Then this packet (or these details) are lost, not the program.
pub(crate) fn guarded<T>(work: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(work)).ok()
}

/// Packets the decoder needs before its output is right.
fn run_up(format: Format) -> u32 {
    match format {
        Format::Alac | Format::Flac => 0,
        Format::AacLc => 3,
        Format::Mp3 => 12,
        // the description of the upper half comes about twice a second
        Format::HeAac | Format::HeAacV2 | Format::XheAac => 32,
    }
}

/// Looks at the first seconds: only the decoder knows what a file really holds. HE-AAC, for one, often pretends to be
/// AAC-LC with half the sample rate.
pub fn examine(file: &mut (impl Read + Seek), codec: &Codec, track: &Track) -> Result<Sound> {
    let mut decoder = Decoder::new(codec, track)?;
    let mut samples = Vec::new();
    let mut shape: Option<Shape> = None;
    // The beginning, or the middle if the beginning is damaged.
    let places = [0, track.count() / 2].into_iter().flat_map(|from| track.samples(from).take(64)).enumerate();
    for (index, sample) in places {
        if index >= 64 && shape.is_some() {
            break;
        }
        let packet = read_packet(file, sample.offset, sample.size)?;
        if let Some(found) = decoder.decode(&packet, &mut samples) {
            // the last packet of a short file may be smaller
            let frame = shape.map_or(found.frame, |s| s.frame.max(found.frame));
            shape = Some(Shape { frame, ..found });
        }
    }
    let shape = shape.ok_or_else(|| Error::damaged("no part of its sound can be read"))?;
    if shape.sample_rate == 0 || shape.channels == 0 || shape.frame == 0 {
        return Err(Error::damaged("no part of its sound can be read"));
    }
    let scale = |time: u64| {
        let time = u128::from(time) * u128::from(shape.sample_rate) / u128::from(track.timescale);
        u64::try_from(time).unwrap_or(u64::MAX)
    };
    let total = u64::from(track.count()) * u64::from(shape.frame);
    let start = scale(track.start).min(total);
    let length = track.length.map_or(u64::MAX, scale).min(total - start);
    if length == 0 {
        return Err(Error::damaged("its sound has no length"));
    }
    Ok(Sound {
        format: shape.format,
        sample_rate: shape.sample_rate,
        channels: shape.channels,
        length,
        frame: shape.frame,
        skip: start + u64::from(shape.delay),
    })
}

fn read_packet(file: &mut (impl Read + Seek), offset: u64, size: u32) -> Result<Vec<u8>> {
    let mut packet = vec![0; size as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut packet)?;
    Ok(packet)
}

/// A stretch of a recording.
#[derive(Debug, Default, PartialEq)]
pub struct Piece {
    /// Interleaved, as many channels as the recording has.
    pub samples: Vec<f32>,
    /// Packets that could not be read and are silent now.
    pub damaged: u32,
}

/// Reads the same book from several threads: everyone has a reader of their own.
pub struct SoundReader<'a> {
    file: BufReader<File>,
    codec: &'a Codec,
    track: &'a Track,
    sound: &'a Sound,
}

impl<'a> SoundReader<'a> {
    pub fn open(path: &Path, codec: &'a Codec, track: &'a Track, sound: &'a Sound) -> Result<Self> {
        Ok(Self { file: BufReader::with_capacity(1 << 18, File::open(path)?), codec, track, sound })
    }

    /// `count` samples per channel from `start` on; silence behind the end of the recording.
    pub fn read(&mut self, start: u64, count: usize) -> Result<Piece> {
        let channels = usize::from(self.sound.channels);
        let frame = u64::from(self.sound.frame);
        let mut piece = Piece { samples: vec![0.0; count * channels], damaged: 0 };
        let wanted =
            count.min(usize::try_from(self.sound.length.saturating_sub(start)).unwrap_or(usize::MAX));
        if wanted == 0 {
            return Ok(piece);
        }
        // Positions in what the decoder would give from the first packet on.
        let from = self.sound.skip + start;
        let to = from + wanted as u64;
        let first = u32::try_from(from / frame).unwrap_or(u32::MAX).min(self.track.count().saturating_sub(1));
        let begin = match (self.sound.format, &self.track.sync) {
            (Format::XheAac, Some(_)) => self.track.sync_before(first),
            (format, _) => self.track.sync_before(first.saturating_sub(run_up(format))),
        };

        let mut decoder = Decoder::new(self.codec, self.track)?;
        let mut samples = Vec::new();
        let mut position = u64::from(begin) * frame;
        let mut place = self.file.stream_position()?;
        let mut packet = Vec::new();
        for sample in self.track.samples(begin) {
            if position >= to {
                break;
            }
            // relative: jumping back and forth would throw the buffer away
            self.file.seek_relative(sample.offset as i64 - place as i64)?;
            packet.resize(sample.size as usize, 0);
            self.file.read_exact(&mut packet)?;
            place = sample.offset + u64::from(sample.size);

            let shape = decoder.decode(&packet, &mut samples);
            let usable =
                shape.filter(|s| s.sample_rate == self.sound.sample_rate && s.frame <= self.sound.frame);
            match usable {
                Some(shape) => {
                    place_samples(&samples, shape.channels, position, from, to, channels, &mut piece.samples)
                }
                None if position + frame > from => {
                    piece.damaged += 1;
                    if u64::from(piece.damaged) > MOST_DAMAGED.max((to - from) / frame / 20) {
                        return Err(Error::damaged("long stretches of its sound cannot be read"));
                    }
                    decoder = Decoder::new(self.codec, self.track)?;
                }
                // still in the run-up
                None => {}
            }
            position += frame;
        }
        while position < to && decoder.drain(&mut samples) {
            let given = samples.len() / channels;
            place_samples(&samples, self.sound.channels, position, from, to, channels, &mut piece.samples);
            position += given.max(1) as u64;
        }
        Ok(piece)
    }
}

/// Copies what belongs into the wanted stretch. `have` and `want` are numbers of channels.
fn place_samples(
    samples: &[f32],
    have: u16,
    position: u64,
    from: u64,
    to: u64,
    want: usize,
    out: &mut [f32],
) {
    let have = usize::from(have).max(1);
    let count = (samples.len() / have) as u64;
    let begin = from.max(position);
    let end = to.min(position + count);
    for at in begin..end {
        let source = &samples[(at - position) as usize * have..][..have];
        let target = &mut out[(at - from) as usize * want..][..want];
        for (channel, value) in target.iter_mut().enumerate() {
            // a mono beginning of a stereo recording
            *value = source[channel.min(have - 1)];
        }
    }
}
