//! Loudness (EBU R 128) and a volume that fits.

use ebur128::{EbuR128, Mode};

use crate::error::{Error, Result};

/// As loud as usual audiobooks. Also the reference level of ReplayGain 2.
pub const USUAL: f32 = -18.0;
/// Highest sample after a change of volume. Lossy encoding adds a little, that is what the distance is for.
const CEILING: f32 = 0.84; // -1.5 dBFS
/// Never raise more than this: a recording that quiet is mostly noise.
const MOST_GAIN: f32 = 24.0;
/// Below this nothing counts as sound.
const SILENCE: f32 = -70.0;

/// Values per second in the curve.
pub const PER_SECOND: u32 = 10;

/// Loudness over time, one value for every 100 ms.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub channels: u16,
    pub curve: Vec<f32>,
    /// Highest sample, 1.0 = full scale.
    pub peak: f32,
}

impl Levels {
    /// Measures whole blocks of 100 ms. `run_up` blocks at the start only settle the filter and are not counted.
    pub fn measure(pcm: &[f32], sample_rate: u32, channels: u16, run_up: usize) -> Result<Self> {
        let failed = |e: ebur128::Error| Error::damaged(format!("its loudness cannot be measured: {e}"));
        let mut meter = EbuR128::new(u32::from(channels), sample_rate, Mode::M).map_err(failed)?;
        let block = (sample_rate / PER_SECOND) as usize * usize::from(channels);
        let mut levels = Self { channels, ..Self::default() };
        for (index, samples) in pcm.chunks(block.max(1)).enumerate() {
            meter.add_frames_f32(samples).map_err(failed)?;
            if index >= run_up {
                let loudness = meter.loudness_window(1000 / PER_SECOND).map_err(failed)? as f32;
                levels.curve.push(if loudness.is_finite() { loudness.max(SILENCE) } else { SILENCE });
                levels.peak = samples.iter().fold(levels.peak, |peak, s| peak.max(s.abs()));
            }
        }
        Ok(levels)
    }

    /// Puts the next stretch behind this one.
    pub fn append(&mut self, next: Levels) {
        self.channels = next.channels;
        self.curve.extend(next.curve);
        self.peak = self.peak.max(next.peak);
    }

    /// Loudness of the whole recording in LUFS (ITU-R BS.1770: blocks of 400 ms, without pauses).
    pub fn integrated(&self) -> f32 {
        let blocks = self.windows(4);
        let mean = |threshold: f32| {
            let loud: Vec<f64> = blocks.iter().copied().filter(|e| lufs(*e) > threshold).collect();
            (!loud.is_empty()).then(|| loud.iter().sum::<f64>() / loud.len() as f64)
        };
        let Some(all) = mean(SILENCE) else {
            return SILENCE;
        };
        mean(lufs(all) - 10.0).map_or(SILENCE, lufs)
    }

    /// Distance between quiet and loud passages in LU (EBU Tech 3342: windows of 3 s).
    pub fn range(&self) -> f32 {
        let mut loud: Vec<f64> = self.windows(30).into_iter().filter(|e| lufs(*e) > SILENCE).collect();
        if loud.is_empty() {
            return 0.0;
        }
        let threshold = lufs(loud.iter().sum::<f64>() / loud.len() as f64) - 20.0;
        loud.retain(|e| lufs(*e) > threshold);
        loud.sort_by(f64::total_cmp);
        let at = |share: f64| {
            loud.get(((loud.len().max(1) - 1) as f64 * share).round() as usize).map_or(0.0, |e| lufs(*e))
        };
        (at(0.95) - at(0.10)).max(0.0)
    }

    /// How loud people hear it: a mono file comes out of two speakers.
    pub fn as_heard(&self) -> f32 {
        self.integrated() + if self.channels == 1 { 3.01 } else { 0.0 }
    }

    /// The gain in dB that brings the recording to `target`.
    pub fn gain_to(&self, target: f32) -> f32 {
        let heard = self.as_heard();
        if heard <= SILENCE + 4.0 { 0.0 } else { (target - heard).clamp(-MOST_GAIN, MOST_GAIN) }
    }

    /// Mean energy of every stretch of `length` values.
    fn windows(&self, length: usize) -> Vec<f64> {
        let energy: Vec<f64> =
            self.curve.iter().map(|l| 10f64.powf((f64::from(*l) + 0.691) / 10.0)).collect();
        if energy.len() < length {
            let count = energy.len().max(1) as f64;
            return vec![energy.iter().sum::<f64>() / count];
        }
        energy.windows(length).map(|w| w.iter().sum::<f64>() / length as f64).collect()
    }
}

fn lufs(energy: f64) -> f32 {
    (10.0 * energy.max(1e-12).log10() - 0.691) as f32
}

/// Samples per channel that [`amplify`] looks to each side.
pub fn margin(sample_rate: u32) -> usize {
    2 * reach(sample_rate)
}

/// 20 ms.
fn reach(sample_rate: u32) -> usize {
    sample_rate as usize / 50
}

/// Changes the volume and holds peaks below the ceiling.
///
/// The gain at each sample depends only on the samples up to `margin` away from it. So it does not matter in which parts
/// a recording is worked on: the result is the same.
pub fn amplify(pcm: &mut [f32], channels: u16, sample_rate: u32, decibels: f32) {
    if decibels == 0.0 {
        return;
    }
    let gain = 10f32.powf(decibels / 20.0);
    let channels = usize::from(channels).max(1);
    pcm.iter_mut().for_each(|s| *s *= gain);
    let allowed: Vec<f32> = pcm
        .chunks_exact(channels)
        .map(|frame| {
            let peak = frame.iter().fold(0f32, |peak, s| peak.max(s.abs()));
            if peak > CEILING { CEILING / peak } else { 1.0 }
        })
        .collect();
    if allowed.iter().all(|a| *a == 1.0) {
        return;
    }
    let reach = reach(sample_rate);
    let smooth = averages(&smallest(&allowed, reach), reach);
    for (frame, gain) in pcm.chunks_exact_mut(channels).zip(smooth) {
        // the average may miss its limit by a rounding error
        frame.iter_mut().for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
    }
}

/// The smallest value within `reach` of each position.
fn smallest(values: &[f32], reach: usize) -> Vec<f32> {
    let mut candidates = std::collections::VecDeque::new();
    let mut out = Vec::with_capacity(values.len());
    for i in 0..values.len() + reach {
        if let Some(value) = values.get(i) {
            while candidates.back().is_some_and(|b| values[*b] >= *value) {
                candidates.pop_back();
            }
            candidates.push_back(i);
        }
        if i >= reach {
            let at = i - reach;
            while candidates.front().is_some_and(|f| *f + reach < at) {
                candidates.pop_front();
            }
            out.push(candidates.front().map_or(1.0, |f| values[*f]));
        }
    }
    out
}

/// The average within `reach` of each position. Behind the ends the gain is 1.
fn averages(values: &[f32], reach: usize) -> Vec<f32> {
    let width = (2 * reach + 1) as f64;
    let at = |i: isize| usize::try_from(i).ok().and_then(|i| values.get(i)).map_or(1.0, |v| f64::from(*v));
    let reach = reach as isize;
    let mut sum: f64 = (-reach..=reach).map(at).sum();
    (0..values.len() as isize)
        .map(|i| {
            let average = sum / width;
            sum += at(i + reach + 1) - at(i - reach);
            average as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: usize, level: impl Fn(f32) -> f32) -> Vec<f32> {
        let sample =
            |i: usize| (i as f32 / 48_000.0, (i as f32 * std::f32::consts::TAU * 997.0 / 48_000.0).sin());
        (0..48_000 * seconds).map(sample).map(|(t, s)| s * level(t)).collect()
    }

    #[test]
    fn a_known_tone() {
        // EBU Tech 3341: a sine at -23 dBFS in both channels measures -23 LUFS
        let mono = tone(20, |_| 10f32.powf(-23.0 / 20.0));
        let stereo: Vec<f32> = mono.iter().flat_map(|s| [*s, *s]).collect();
        let levels = Levels::measure(&stereo, 48_000, 2, 0).unwrap();
        assert!((levels.integrated() + 23.0).abs() < 0.1, "{}", levels.integrated());
        let levels = Levels::measure(&mono, 48_000, 1, 0).unwrap();
        assert!((levels.as_heard() + 23.0).abs() < 0.1, "{}", levels.as_heard());
        assert!((levels.gain_to(USUAL) - 5.0).abs() < 0.1);
    }

    #[test]
    fn the_same_as_the_library_calculates() {
        let pcm = tone(60, |t| if t % 7.0 < 2.0 { 0.0 } else { 0.05 + 0.4 * (t * 0.3).sin().abs() });
        let mut library = EbuR128::new(1, 48_000, Mode::I | Mode::LRA).unwrap();
        library.add_frames_f32(&pcm).unwrap();
        // in two parts, as the app does it
        let mut levels = Levels::measure(&pcm[..48_000 * 30], 48_000, 1, 0).unwrap();
        levels.append(Levels::measure(&pcm[48_000 * 29..], 48_000, 1, 10).unwrap());
        assert_eq!(levels.curve.len(), 600);
        assert!((levels.integrated() - library.loudness_global().unwrap() as f32).abs() < 0.05);
        assert!((levels.range() - library.loudness_range().unwrap() as f32).abs() < 1.0);
    }

    #[test]
    fn silence_stays_silence() {
        let levels = Levels::measure(&[0.0; 48_000], 48_000, 1, 0).unwrap();
        assert_eq!((levels.integrated(), levels.range(), levels.gain_to(USUAL)), (SILENCE, 0.0, 0.0));
        assert_eq!(Levels::default().gain_to(USUAL), 0.0);
    }

    #[test]
    fn peaks_stay_below_the_ceiling_and_parts_fit_together() {
        let pcm = tone(2, |t| if (0.9..0.93).contains(&t) { 0.9 } else { 0.1 });
        let mut whole = pcm.clone();
        amplify(&mut whole, 1, 48_000, 12.0);
        let peak = whole.iter().fold(0f32, |p, s| p.max(s.abs()));
        assert!((0.8..=CEILING + 1e-4).contains(&peak), "{peak}");
        // far away from the peak only the gain counts
        assert!((whole[1000] / pcm[1000] - 3.98).abs() < 0.01);
        // the same samples, worked on separately with a margin
        let (cut, margin) = (43_500, margin(48_000));
        let mut second = pcm[cut - margin..].to_vec();
        amplify(&mut second, 1, 48_000, 12.0);
        for (a, b) in whole[cut..].iter().zip(&second[margin..]) {
            assert!((a - b).abs() < 1e-4);
        }
    }
}
