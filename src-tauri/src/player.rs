//! Listening to a passage: the original and the converted version run side by side, one of them can be heard.
//!
//! The sound goes to the sound card from here and not from the interface: WebKitGTK on Linux can play nothing without
//! additional packages, and switching between both versions has to happen at the same moment of the recording.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use m4b::preview::Passage;
use serde::Serialize;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::library::lock;

/// Where the player is, and whether it still plays.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "PlayerState.ts")]
pub struct PlayerState {
    /// Milliseconds since the start of the passage.
    pub position_ms: u32,
    pub playing: bool,
}

/// Both versions in stereo at the rate of the sound card.
struct Tracks {
    before: Vec<f32>,
    /// Empty when there is only the original.
    after: Vec<f32>,
    rate: u32,
    /// Next sample to play.
    position: AtomicUsize,
    /// The converted version is the one to be heard.
    converted: AtomicBool,
    /// The sound card is gone.
    broken: AtomicBool,
    volume: f32,
}

impl Tracks {
    fn length(&self) -> usize {
        self.before.len() / 2
    }

    fn at(track: &[f32], index: usize) -> [f32; 2] {
        track.get(index * 2..index * 2 + 2).map_or([0.0; 2], |s| [s[0], s[1]])
    }

    /// Volume at the edges of the passage: 10 ms up and down, or it clicks.
    fn edge(&self, index: usize) -> f32 {
        let ramp = (self.rate / 100).max(1) as f32;
        let to_end = self.length().saturating_sub(index) as f32;
        (index as f32 / ramp).min(to_end / ramp).clamp(0.0, 1.0)
    }

    /// The next sample. `blend` (0 = original, 1 = converted) moves within 10 ms.
    fn next(&self, index: usize, blend: &mut f32) -> [f32; 2] {
        let wanted = if self.converted.load(Ordering::Relaxed) && !self.after.is_empty() { 1.0 } else { 0.0 };
        let step = 100.0 / self.rate as f32;
        *blend += (wanted - *blend).clamp(-step, step);
        let (before, after) = (Self::at(&self.before, index), Self::at(&self.after, index));
        let volume = self.edge(index) * self.volume;
        [0, 1].map(|c| (before[c] * (1.0 - *blend) + after[c] * *blend) * volume)
    }
}

struct Session {
    tracks: Arc<Tracks>,
    /// Stops when it is dropped.
    _stream: cpal::Stream,
}

#[derive(Default)]
pub struct Player {
    session: Mutex<Option<Session>>,
    /// Counts the requests: a passage that is ready too late is not played any more.
    request: AtomicU32,
}

/// The sound card, as far as it is needed before the sound is there.
pub struct Speaker {
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
}

impl Speaker {
    pub fn open() -> AppResult<Self> {
        let device = cpal::default_host().default_output_device();
        let device = device.ok_or_else(|| AppError::Speaker("no device".into()))?;
        let config = device.default_output_config().map_err(|e| AppError::Speaker(e.to_string()))?;
        Ok(Self { device, config })
    }

    pub fn rate(&self) -> u32 {
        self.config.sample_rate()
    }

    fn stream(&self, tracks: &Arc<Tracks>) -> Result<cpal::Stream, cpal::Error> {
        match self.config.sample_format() {
            SampleFormat::I16 => self.stream_of::<i16>(tracks),
            SampleFormat::U16 => self.stream_of::<u16>(tracks),
            SampleFormat::I32 => self.stream_of::<i32>(tracks),
            SampleFormat::F64 => self.stream_of::<f64>(tracks),
            _ => self.stream_of::<f32>(tracks),
        }
    }

    fn stream_of<T: SizedSample + FromSample<f32>>(
        &self,
        tracks: &Arc<Tracks>,
    ) -> Result<cpal::Stream, cpal::Error> {
        let config = self.config.config();
        let channels = usize::from(config.channels).max(1);
        let (playing, failed) = (tracks.clone(), tracks.clone());
        let mut blend = if tracks.converted.load(Ordering::Relaxed) { 1.0 } else { 0.0 };
        // This runs on the thread of the sound card: no locks, no memory, no waiting.
        let fill = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let mut index = playing.position.load(Ordering::Relaxed);
            for frame in data.chunks_mut(channels) {
                let [left, right] = playing.next(index, &mut blend);
                index += 1;
                if let [only] = frame {
                    *only = T::from_sample((left + right) * 0.5);
                } else {
                    for (channel, out) in frame.iter_mut().enumerate() {
                        *out = T::from_sample([left, right].get(channel).copied().unwrap_or(0.0));
                    }
                }
            }
            playing.position.store(index.min(playing.length()), Ordering::Relaxed);
        };
        let error = move |e| {
            log::warn!("sound output: {e}");
            failed.broken.store(true, Ordering::Relaxed);
        };
        self.device.build_output_stream(config, fill, error, None)
    }
}

impl Player {
    /// A new request ends the one before.
    pub fn begin(&self) -> u32 {
        self.stop();
        self.request.load(Ordering::Relaxed)
    }

    pub fn is_current(&self, request: u32) -> bool {
        self.request.load(Ordering::Relaxed) == request
    }

    pub fn stop(&self) {
        self.request.fetch_add(1, Ordering::Relaxed);
        lock(&self.session).take();
    }

    pub fn play(
        &self,
        request: u32,
        speaker: &Speaker,
        passages: [Option<Passage>; 2],
        converted: bool,
        silent: bool,
    ) -> AppResult<()> {
        let rate = speaker.rate();
        let [before, after] = passages.map(|p| p.map(|p| p.for_playing(rate)).transpose());
        let tracks = Arc::new(Tracks {
            before: before?.map(|p| p.samples).unwrap_or_default(),
            after: after?.map(|p| p.samples).unwrap_or_default(),
            rate,
            position: AtomicUsize::new(0),
            converted: AtomicBool::new(converted),
            broken: AtomicBool::new(false),
            volume: if silent { 0.0 } else { 1.0 },
        });
        let failed = |e: cpal::Error| AppError::Speaker(e.to_string());
        let stream = speaker.stream(&tracks).map_err(failed)?;
        let mut session = lock(&self.session);
        if !self.is_current(request) {
            return Ok(());
        }
        stream.play().map_err(failed)?;
        *session = Some(Session { tracks, _stream: stream });
        Ok(())
    }

    /// Which of the two versions is to be heard.
    pub fn choose(&self, converted: bool) {
        if let Some(session) = &*lock(&self.session) {
            session.tracks.converted.store(converted, Ordering::Relaxed);
        }
    }

    pub fn state(&self, request: u32) -> PlayerState {
        let session = lock(&self.session);
        let tracks = session.as_ref().filter(|_| self.is_current(request)).map(|s| &s.tracks);
        tracks.map_or(PlayerState { position_ms: 0, playing: false }, |t| {
            let position = t.position.load(Ordering::Relaxed);
            PlayerState {
                position_ms: (position as u64 * 1000 / u64::from(t.rate.max(1))) as u32,
                playing: position < t.length() && !t.broken.load(Ordering::Relaxed),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(after: bool) -> Tracks {
        Tracks {
            before: vec![0.5; 4000],
            after: if after { vec![-0.5; 4000] } else { Vec::new() },
            rate: 48_000,
            position: AtomicUsize::new(0),
            converted: AtomicBool::new(false),
            broken: AtomicBool::new(false),
            volume: 1.0,
        }
    }

    #[test]
    fn begins_and_ends_softly() {
        let tracks = tracks(false);
        let mut blend = 0.0;
        let sound: Vec<f32> = (0..2100).map(|i| tracks.next(i, &mut blend)[0]).collect();
        assert_eq!((sound[0], sound[1000], sound[2000], sound[2099]), (0.0, 0.5, 0.0, 0.0));
        assert!(sound.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01));
    }

    #[test]
    fn switches_without_a_click() {
        let tracks = tracks(true);
        let mut blend = 0.0;
        assert_eq!(tracks.next(900, &mut blend), [0.5, 0.5]);
        tracks.converted.store(true, Ordering::Relaxed);
        let sound: Vec<f32> = (901..1500).map(|i| tracks.next(i, &mut blend)[1]).collect();
        assert!(sound.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01));
        assert!((sound[598] + 0.5).abs() < 1e-3);
    }

    #[test]
    fn late_passages_are_dropped() {
        let player = Player::default();
        let first = player.begin();
        assert!(player.is_current(first));
        let second = player.begin();
        assert!(!player.is_current(first) && player.is_current(second));
        assert_eq!(player.state(first), PlayerState { position_ms: 0, playing: false });
    }
}
