use std::ffi::{c_int, c_uint, c_void};

use crate::ffi::{self, AacEncInfo, BufferDesc, InArgs, OutArgs};
use crate::{Encoder, Error, Packet, Profile, Stream};

const AOT: c_int = 0x0100;
const BITRATE: c_int = 0x0101;
const BITRATE_MODE: c_int = 0x0102;
const SAMPLE_RATE: c_int = 0x0103;
const CHANNEL_MODE: c_int = 0x0106;
const CHANNEL_ORDER: c_int = 0x0107;
const AFTERBURNER: c_int = 0x0200;
const TRANSPORT: c_int = 0x0300;
const SIGNALING: c_int = 0x0302;

const IN_AUDIO_DATA: c_int = 0;
const OUT_BITSTREAM: c_int = 3;
const END_OF_FILE: c_int = 0x0080;

/// AAC-LC, HE-AAC and HE-AAC v2.
pub struct AacEncoder {
    handle: *mut c_void,
    stream: Stream,
    input: Vec<i16>,
    output: Vec<u8>,
}

// The library keeps all of its state behind the handle and has no thread of its own.
unsafe impl Send for AacEncoder {}

impl AacEncoder {
    pub fn new(profile: Profile, sample_rate: u32, channels: u16, bitrate: u32) -> Result<Self, Error> {
        let mut encoder = Self {
            handle: std::ptr::null_mut(),
            stream: Stream { config: Vec::new(), sample_rate, channels, frame: 0, delay: 0 },
            input: Vec::new(),
            output: Vec::new(),
        };
        // SAFETY: `handle` is written by the call and stays valid until `drop`.
        check("aacEncOpen", unsafe { ffi::aacEncOpen(&mut encoder.handle, 0, c_uint::from(channels)) })?;
        let object_type = match profile {
            Profile::Lc => 2,
            Profile::He => 5,
            Profile::HeV2 => 29,
        };
        for (parameter, value) in [
            (AOT, object_type),
            (SAMPLE_RATE, sample_rate),
            (CHANNEL_MODE, u32::from(channels)),
            (CHANNEL_ORDER, 1),
            (BITRATE_MODE, 0),
            (BITRATE, bitrate),
            // plain access units, as MP4 files hold them
            (TRANSPORT, 0),
            // HE-AAC in a form that old players for AAC-LC accept too (they play it with less treble)
            (SIGNALING, 1),
            // slower, but audibly better: the library's own recommendation
            (AFTERBURNER, 1),
        ] {
            // SAFETY: open handle, plain values.
            check("aacEncoder_SetParam", unsafe {
                ffi::aacEncoder_SetParam(encoder.handle, parameter, value)
            })?;
        }
        // SAFETY: a call without buffers applies the parameters (documented use).
        check("aacEncEncode", unsafe {
            ffi::aacEncEncode(
                encoder.handle,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        })?;
        // Impossible bitrates are not refused but silently changed. Whoever asked for one must hear about it.
        // SAFETY: open handle.
        let given = unsafe { ffi::aacEncoder_GetParam(encoder.handle, BITRATE) };
        if given != bitrate {
            return Err(Error::Encoder { call: "bitrate", code: given as c_int });
        }
        // SAFETY: the struct holds only integers, zero is a valid value for each of them.
        let mut info: AacEncInfo = unsafe { std::mem::zeroed() };
        // SAFETY: open handle, `info` outlives the call.
        check("aacEncInfo", unsafe { ffi::aacEncInfo(encoder.handle, &mut info) })?;
        let size = (info.config_size as usize).min(info.config.len());
        encoder.stream.config = info.config[..size].to_vec();
        encoder.stream.frame = info.frame_length;
        // Without the part that the player's SBR module adds: that is what edit lists expect (aacenc_lib.h, nDelayCore).
        encoder.stream.delay = info.delay_core;
        encoder.output = vec![0; info.max_out_bytes as usize];
        Ok(encoder)
    }

    /// Offers the samples from `from` on (`None` = end of the recording). Returns how many were taken, `None` at the end.
    fn step(&mut self, from: Option<usize>, packets: &mut Vec<Packet>) -> Result<Option<usize>, Error> {
        let samples: &mut [i16] = match from {
            Some(from) => &mut self.input[from..],
            None => &mut [],
        };
        let count = if from.is_some() { samples.len() as c_int } else { -1 };
        let mut in_pointer = samples.as_mut_ptr().cast::<c_void>();
        let mut in_id = IN_AUDIO_DATA;
        let mut in_size = std::mem::size_of_val(samples) as c_int;
        let mut in_element = 2;
        let input = BufferDesc {
            count: 1,
            buffers: &mut in_pointer,
            identifiers: &mut in_id,
            sizes: &mut in_size,
            element_sizes: &mut in_element,
        };
        let mut out_pointer = self.output.as_mut_ptr().cast::<c_void>();
        let mut out_id = OUT_BITSTREAM;
        let mut out_size = self.output.len() as c_int;
        let mut out_element = 1;
        let output = BufferDesc {
            count: 1,
            buffers: &mut out_pointer,
            identifiers: &mut out_id,
            sizes: &mut out_size,
            element_sizes: &mut out_element,
        };
        let in_args = InArgs { samples: count, anc_bytes: 0 };
        let mut out_args = OutArgs::default();
        // SAFETY: both buffers live longer than the call and their sizes are passed along.
        let code = unsafe { ffi::aacEncEncode(self.handle, &input, &output, &in_args, &mut out_args) };
        if code == END_OF_FILE {
            return Ok(None);
        }
        check("aacEncEncode", code)?;
        if out_args.bytes > 0 {
            let data = self.output[..out_args.bytes as usize].to_vec();
            packets.push(Packet { data, sync: true });
        }
        Ok(Some(out_args.samples.max(0) as usize))
    }
}

impl Encoder for AacEncoder {
    fn stream(&self) -> &Stream {
        &self.stream
    }

    fn encode(&mut self, pcm: &[f32], packets: &mut Vec<Packet>) -> Result<(), Error> {
        self.input.clear();
        self.input.extend(pcm.iter().map(|s| (s * 32768.0).round().clamp(-32768.0, 32767.0) as i16));
        let mut position = 0;
        while position < self.input.len() {
            match self.step(Some(position), packets)? {
                Some(0) | None => {
                    return Err(Error::Encoder { call: "aacEncEncode", code: END_OF_FILE });
                }
                Some(taken) => position += taken,
            }
        }
        Ok(())
    }

    fn finish(&mut self, packets: &mut Vec<Packet>) -> Result<(), Error> {
        while self.step(None, packets)?.is_some() {}
        Ok(())
    }
}

impl Drop for AacEncoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: opened in `new`, closed only here.
            unsafe { ffi::aacEncClose(&mut self.handle) };
        }
    }
}

fn check(call: &'static str, code: c_int) -> Result<(), Error> {
    if code == 0 { Ok(()) } else { Err(Error::Encoder { call, code }) }
}
