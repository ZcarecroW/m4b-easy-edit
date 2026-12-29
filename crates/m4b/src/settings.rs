//! What the user wants, and what the encoders make of it.

use crate::error::{Error, Result};
use crate::sound::{Format, Sound};

/// The sound a book is to get.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// [`Format::AacLc`], [`Format::HeAac`] or [`Format::XheAac`]. HE-AAC v2 is chosen by itself where it is better.
    pub format: Format,
    /// kbit/s for all channels together.
    pub kbits: u32,
    /// 1 or 2; `None` = like the original.
    pub channels: Option<u16>,
    /// `None` = what suits the bitrate.
    pub sample_rate: Option<u32>,
    /// Wanted loudness in LUFS; `None` = leave the volume alone.
    pub loudness: Option<f32>,
}

/// The same with every "automatic" decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub format: Format,
    pub kbits: u32,
    pub channels: u16,
    pub sample_rate: u32,
    pub loudness: Option<f32>,
}

/// Four steps from "small" to "best" for a voice.
pub fn steps(format: Format, channels: u16) -> [u32; 4] {
    match (format, channels) {
        (Format::XheAac, 1) => [16, 24, 32, 48],
        (Format::XheAac, _) => [24, 32, 48, 64],
        (Format::HeAac | Format::HeAacV2, 1) => [24, 32, 48, 64],
        (Format::HeAac | Format::HeAacV2, _) => [32, 48, 64, 96],
        (_, 1) => [48, 64, 96, 128],
        (_, _) => [64, 96, 128, 192],
    }
}

/// The bitrates that can be chosen for a recording, in kbit/s. The encoders accept every one of them (tests/settings.rs).
pub fn bitrates(format: Format, original: u32, channels: u16) -> Vec<u32> {
    let possible =
        |kbits: &u32| fits(format, automatic_rate(format, original, channels, *kbits), channels, *kbits);
    sensible(format, channels).iter().copied().filter(possible).collect()
}

/// AAC packets have a largest size: 6 bits per sample and channel.
fn fits(format: Format, sample_rate: u32, channels: u16, kbits: u32) -> bool {
    format == Format::XheAac || kbits * 1000 <= sample_rate * u32::from(channels) * 6
}

fn sensible(format: Format, channels: u16) -> &'static [u32] {
    match (format, channels) {
        (Format::XheAac, 1) => &[12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 128],
        (Format::XheAac, _) => &[16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 128, 160, 192],
        (Format::HeAac | Format::HeAacV2, 1) => &[16, 20, 24, 28, 32, 40, 48, 56, 64],
        (Format::HeAac | Format::HeAacV2, _) => &[16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128],
        (_, 1) => &[24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192],
        (_, _) => &[32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    }
}

/// Up to here a voice in stereo sounds better as one channel plus a description of the stereo image
/// (aacenc_lib.h, "Recommended Sampling Rate and Bitrate Combinations").
const PARAMETRIC_STEREO_UP_TO: u32 = 32;

impl Settings {
    /// Sensible settings for a book: small, plays nearly everywhere, sounds like the original.
    pub fn suggested(sound: &Sound) -> Self {
        let channels = sound.channels.min(2);
        Self {
            format: Format::HeAac,
            kbits: steps(Format::HeAac, channels)[1],
            channels: None,
            sample_rate: None,
            loudness: None,
        }
    }

    pub fn plan(&self, sound: &Sound) -> Result<Plan> {
        let channels = self.channels.unwrap_or(sound.channels).clamp(1, 2);
        let kbits = self.kbits;
        let format = match self.format {
            Format::HeAac | Format::HeAacV2 if channels == 2 && kbits <= PARAMETRIC_STEREO_UP_TO => {
                Format::HeAacV2
            }
            Format::HeAac | Format::HeAacV2 => Format::HeAac,
            Format::AacLc => Format::AacLc,
            Format::XheAac => Format::XheAac,
            other => return Err(Error::Settings(format!("{other:?} cannot be written"))),
        };
        if !bitrates(format, sound.sample_rate, channels).contains(&kbits) {
            return Err(Error::Settings(format!("{format:?} with {channels} channels at {kbits} kbit/s")));
        }
        let sample_rate = match self.sample_rate {
            Some(rate) if sample_rates(format, sound.sample_rate, channels, kbits).contains(&rate) => rate,
            Some(rate) => {
                return Err(Error::Settings(format!("{format:?} at {rate} Hz and {kbits} kbit/s")));
            }
            None => automatic_rate(format, sound.sample_rate, channels, kbits),
        };
        if let Some(target) = self.loudness
            && !(-31.0..=-10.0).contains(&target)
        {
            return Err(Error::Settings(format!("a loudness of {target} LUFS")));
        }
        Ok(Plan { format, kbits, channels, sample_rate, loudness: self.loudness })
    }
}

impl Plan {
    /// Size of the sound, in bytes. Never more than 1 or 2 % off: the encoders keep their bitrate.
    pub fn bytes(&self, seconds: f64) -> u64 {
        // xHE-AAC repeats a little at every start point; all formats need an index entry per packet
        let extra = if self.format == Format::XheAac { 1.02 } else { 1.0 };
        let frame = if self.format == Format::AacLc { 1024.0 } else { 2048.0 };
        let index = 4.0 * seconds * f64::from(self.sample_rate) / frame;
        (f64::from(self.kbits) * 125.0 * seconds * extra + index) as u64
    }
}

/// Sample rates that can be chosen by hand. Never above the original: that only costs bits.
pub fn sample_rates(format: Format, original: u32, channels: u16, kbits: u32) -> Vec<u32> {
    let automatic = automatic_rate(format, original, channels, kbits);
    let all: &[u32] = match format {
        Format::AacLc => &[16_000, 22_050, 24_000, 32_000, 44_100, 48_000],
        Format::HeAac | Format::HeAacV2 => &[32_000, 44_100, 48_000],
        // it always runs at 44.1 or 48 kHz and decides about everything below itself
        _ => &[],
    };
    let possible = |rate: u32| fits(format, rate, channels, kbits);
    all.iter()
        .copied()
        .filter(|r| *r == automatic || (*r <= original && possible(*r)))
        .chain(xhe(format, automatic))
        .collect()
}

fn xhe(format: Format, automatic: u32) -> Option<u32> {
    (format == Format::XheAac).then_some(automatic)
}

fn automatic_rate(format: Format, original: u32, channels: u16, kbits: u32) -> u32 {
    let family = if original.is_multiple_of(11_025) { 44_100 } else { 48_000 };
    match format {
        Format::XheAac => family,
        Format::HeAac | Format::HeAacV2 => match original {
            32_000 | 44_100 | 48_000 => original,
            // too low for it: the encoder needs the double rate, its lower half is then the original
            8_000 | 16_000 => 32_000,
            _ => family,
        },
        _ => {
            // Fraunhofer's table: which rates suit the bitrate, and which one is best
            let (suitable, best): (&[u32], u32) = match (channels, kbits) {
                (1, ..32) => (&[16_000, 22_050, 24_000], 24_000),
                (1, 32..56) => (&[32_000], 32_000),
                (1, 56..=160) => (&[32_000, 44_100, 48_000], 44_100),
                (1, _) => (&[48_000, 44_100], 44_100),
                (_, ..40) => (&[16_000, 22_050, 24_000], 22_050),
                (_, 40..96) => (&[32_000], 32_000),
                (_, 96..112) => (&[32_000, 44_100, 48_000], 32_000),
                (_, _) => (&[32_000, 44_100, 48_000], 44_100),
            };
            if suitable.contains(&original) {
                original
            } else if original > best {
                // half of 88.2 or 96 kHz rather than a crooked ratio
                if best >= 44_100 { family } else { best }
            } else {
                let rates = [8_000, 11_025, 12_000, 16_000, 22_050, 24_000];
                rates.into_iter().find(|rate| original <= *rate).unwrap_or(32_000)
            }
        }
    }
}
