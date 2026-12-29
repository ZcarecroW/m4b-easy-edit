use std::ffi::{c_int, c_uint, c_void};

use crate::ffi::{self, AccessUnit, StreamConfig};
use crate::loudness::Handle;
use crate::{Encoder, Error, Loudness, Packet, Stream};

/// Return codes from here on are errors, smaller ones are remarks.
const FIRST_ERROR: c_int = 100_000;

const OBJECT_TYPE: c_int = 10;
const BITRATE_MODE: c_int = 20;
const BITRATE: c_int = 30;
const OUTPUT_RATE: c_int = 70;
const TRANSPORT: c_int = 100;
const START_POINTS: c_int = 110;
const START_POINT_EVERY_MS: c_int = 120;
const START_POINT_EVERY_SAMPLES: c_int = 130;
const STREAM_ID: c_int = 160;
const OUTPUT_SIZE: c_int = 210;
const PRIMING: c_int = 260;
const FRAME: c_int = 280;
const SAMPLES_NEXT: c_int = 290;
const LOUDNESS: c_int = 427;

const FORMAT_INT: c_int = 5;
const USAC: c_int = 42;
/// "Immediate playout frame": holds everything a player needs to start there.
const IMMEDIATE_PLAYOUT: c_int = 3;
const READY_TO_CLOSE: c_int = 4;

/// Players jump to such points. More of them make jumping faster and the file bigger.
const START_POINT_MS: c_int = 4000;

/// xHE-AAC (USAC): made for speech at low rates, carries the loudness of the recording.
pub struct XheEncoder {
    handle: *mut c_void,
    stream: Stream,
    /// Packets from one start point to the next. The first packet always is one.
    start_point_every: u32,
    pending: Vec<f32>,
    output: Vec<u8>,
}

// The library keeps all of its state behind the handle and has no thread of its own.
unsafe impl Send for XheEncoder {}

impl XheEncoder {
    /// `bitrate`: multiples of 2000.
    pub fn new(bitrate: u32, loudness: &Loudness) -> Result<Self, Error> {
        let measured = Handle::import(loudness)?;
        let config = Config::open(loudness.sample_rate, loudness.channels)?;
        config.set("bitrate mode", BITRATE_MODE, 0)?;
        config.set("bitrate", BITRATE, bitrate as c_int)?;
        config.set("object type", OBJECT_TYPE, USAC)?;
        config.set("transport", TRANSPORT, 0)?;
        config.set("stream id", STREAM_ID, 0)?;
        config.set("start points", START_POINTS, 1)?;
        config.set("start point interval", START_POINT_EVERY_MS, START_POINT_MS)?;
        // SAFETY: `measured` outlives the configuration and `IIS_xHEAACEnc_Open`, which copies the values.
        check("Config loudness", unsafe {
            ffi::IIS_xHEAACEnc_Config_AddParamValuePointer(config.0, LOUDNESS, measured.0)
        })?;
        // SAFETY: open configuration.
        check("Config_Finalize", unsafe { ffi::IIS_xHEAACEnc_Config_Finalize(config.0) })?;

        let mut encoder = Self {
            handle: std::ptr::null_mut(),
            stream: Stream {
                config: Vec::new(),
                sample_rate: loudness.sample_rate,
                channels: loudness.channels,
                frame: 0,
                delay: 0,
            },
            start_point_every: 1,
            pending: Vec::new(),
            output: Vec::new(),
        };
        // SAFETY: the call writes the handle, freed in `drop`.
        check("Open", unsafe { ffi::IIS_xHEAACEnc_Open(&mut encoder.handle, config.0) })?;

        let mut description = StreamConfig { bits: 0, bytes: [0; 128] };
        // SAFETY: open handle, `description` outlives the call.
        check("GetAscInfo", unsafe { ffi::IIS_xHEAACEnc_GetAscInfo(encoder.handle, &mut description) })?;
        let size = (description.bits.div_ceil(8) as usize).min(description.bytes.len());
        encoder.stream.config = description.bytes[..size].to_vec();
        encoder.stream.sample_rate = encoder.get(OUTPUT_RATE)?;
        encoder.stream.frame = encoder.get(FRAME)?;
        encoder.stream.delay = encoder.get(PRIMING)?;
        encoder.start_point_every =
            (encoder.get(START_POINT_EVERY_SAMPLES)? / encoder.stream.frame.max(1)).max(1);
        encoder.output = vec![0; encoder.get(OUTPUT_SIZE)?.max(20_480) as usize];
        Ok(encoder)
    }

    pub fn start_point_every(&self) -> u32 {
        self.start_point_every
    }

    fn get(&self, tag: c_int) -> Result<u32, Error> {
        let mut value: c_int = 0;
        // SAFETY: the library writes one int to `value`.
        check("GetParam", unsafe {
            ffi::IIS_xHEAACEnc_GetParam(self.handle, tag, FORMAT_INT, (&raw mut value).cast::<c_void>(), 4)
        })?;
        Ok(value.max(0) as u32)
    }

    fn state(&self) -> Result<c_int, Error> {
        let mut state = 0;
        // SAFETY: the library writes one int to `state`.
        check("GetEncoderState", unsafe { ffi::IIS_xHEAACEnc_GetEncoderState(self.handle, &mut state) })?;
        Ok(state)
    }

    /// Hands over the first `count` waiting samples; none at all means "the recording is over".
    fn step(&mut self, count: usize, packets: &mut Vec<Packet>) -> Result<(), Error> {
        let samples = if count == 0 { std::ptr::null() } else { self.pending.as_ptr() };
        let mut bytes: c_int = 0;
        let mut unit = AccessUnit::default();
        // SAFETY: `count` samples are readable, `output` is as large as stated.
        check("EncodeFrame", unsafe {
            ffi::IIS_xHEAACEnc_EncodeFrame(
                self.handle,
                samples,
                count as c_int,
                self.output.as_mut_ptr(),
                &mut bytes,
                self.output.len() as c_uint,
                &mut unit,
            )
        })?;
        self.pending.drain(..count);
        if bytes > 0 {
            let data = self.output[..bytes as usize].to_vec();
            packets.push(Packet { data, sync: unit.sync == IMMEDIATE_PLAYOUT });
        }
        Ok(())
    }
}

impl Encoder for XheEncoder {
    fn stream(&self) -> &Stream {
        &self.stream
    }

    fn encode(&mut self, pcm: &[f32], packets: &mut Vec<Packet>) -> Result<(), Error> {
        self.pending.extend(pcm.iter().map(|s| s.clamp(-1.0, 1.0)));
        loop {
            let needed = self.get(SAMPLES_NEXT)? as usize;
            if needed == 0 || self.pending.len() < needed {
                return Ok(());
            }
            self.step(needed, packets)?;
        }
    }

    fn finish(&mut self, packets: &mut Vec<Packet>) -> Result<(), Error> {
        let rest = self.pending.len();
        if rest > 0 {
            self.step(rest, packets)?;
        }
        while self.state()? != READY_TO_CLOSE {
            self.step(0, packets)?;
        }
        Ok(())
    }
}

impl Drop for XheEncoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: opened in `new`, closed only here.
            unsafe { ffi::IIS_xHEAACEnc_Delete(self.handle) };
        }
    }
}

struct Config(*mut c_void);

impl Config {
    fn open(sample_rate: u32, channels: u16) -> Result<Self, Error> {
        let mut config = std::ptr::null_mut();
        // SAFETY: the call writes the handle, freed in `drop`.
        check("Config_Open", unsafe {
            ffi::IIS_xHEAACEnc_Config_Open(&mut config, sample_rate as c_int, c_int::from(channels))
        })?;
        Ok(Self(config))
    }

    fn set(&self, what: &'static str, tag: c_int, value: c_int) -> Result<(), Error> {
        // SAFETY: open configuration, plain value.
        check(what, unsafe { ffi::IIS_xHEAACEnc_Config_AddParamValueInt(self.0, tag, value) })
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, closed only here.
        unsafe { ffi::IIS_xHEAACEnc_Config_Delete(self.0) };
    }
}

pub(crate) fn check(call: &'static str, code: c_int) -> Result<(), Error> {
    if (0..FIRST_ERROR).contains(&code) { Ok(()) } else { Err(Error::Encoder { call, code }) }
}
