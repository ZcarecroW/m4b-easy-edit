//! The few C functions that are used. Signatures: `aacenc_lib.h` and `xHEAACEnc.h` in `vendor/fdk-aac`.

use std::ffi::{c_int, c_uint, c_void};

#[repr(C)]
pub struct AacEncInfo {
    pub max_out_bytes: c_uint,
    pub max_anc_bytes: c_uint,
    pub in_buf_fill_level: c_uint,
    pub input_channels: c_uint,
    pub frame_length: c_uint,
    pub delay: c_uint,
    pub delay_core: c_uint,
    pub config: [u8; 64],
    pub config_size: c_uint,
}

#[repr(C)]
pub struct BufferDesc {
    pub count: c_int,
    pub buffers: *mut *mut c_void,
    pub identifiers: *mut c_int,
    pub sizes: *mut c_int,
    pub element_sizes: *mut c_int,
}

#[repr(C)]
pub struct InArgs {
    pub samples: c_int,
    pub anc_bytes: c_int,
}

#[repr(C)]
#[derive(Default)]
pub struct OutArgs {
    pub bytes: c_int,
    pub samples: c_int,
    pub anc_bytes: c_int,
    pub bit_reservoir: c_int,
}

#[repr(C)]
#[derive(Default)]
pub struct AccessUnit {
    pub offset: c_uint,
    pub size: c_uint,
    pub valid_samples: c_uint,
    pub sync: c_int,
}

#[repr(C)]
pub struct StreamConfig {
    pub bits: c_uint,
    pub bytes: [u8; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LoudnessSetup {
    pub sample_rate: c_uint,
    pub channels: c_int,
    pub length: u64,
    pub length_known: c_uint,
}

unsafe extern "C" {
    pub fn aacEncOpen(encoder: *mut *mut c_void, modules: c_uint, max_channels: c_uint) -> c_int;
    pub fn aacEncClose(encoder: *mut *mut c_void) -> c_int;
    pub fn aacEncoder_SetParam(encoder: *mut c_void, parameter: c_int, value: c_uint) -> c_int;
    pub fn aacEncoder_GetParam(encoder: *mut c_void, parameter: c_int) -> c_uint;
    pub fn aacEncInfo(encoder: *mut c_void, info: *mut AacEncInfo) -> c_int;
    pub fn aacEncEncode(
        encoder: *mut c_void,
        input: *const BufferDesc,
        output: *const BufferDesc,
        in_args: *const InArgs,
        out_args: *mut OutArgs,
    ) -> c_int;

    pub fn IIS_xHEAACEnc_Config_Open(config: *mut *mut c_void, sample_rate: c_int, channels: c_int) -> c_int;
    pub fn IIS_xHEAACEnc_Config_AddParamValueInt(config: *mut c_void, tag: c_int, value: c_int) -> c_int;
    pub fn IIS_xHEAACEnc_Config_AddParamValuePointer(
        config: *mut c_void,
        tag: c_int,
        value: *const c_void,
    ) -> c_int;
    pub fn IIS_xHEAACEnc_Config_Finalize(config: *mut c_void) -> c_int;
    pub fn IIS_xHEAACEnc_Config_Delete(config: *mut c_void) -> c_int;

    pub fn IIS_xHEAACEnc_Loudness_Open(loudness: *mut *mut c_void, setup: LoudnessSetup) -> c_int;
    pub fn IIS_xHEAACEnc_Loudness_Measure(loudness: *mut c_void, samples: *const f32, count: c_int) -> c_int;
    pub fn IIS_xHEAACEnc_Loudness_Export(
        loudness: *mut c_void,
        data: *mut *const u8,
        size: *mut c_uint,
    ) -> c_int;
    pub fn IIS_xHEAACEnc_Loudness_Import(loudness: *mut c_void, data: *const u8, size: c_uint) -> c_int;
    pub fn IIS_xHEAACEnc_Loudness_Delete(loudness: *mut c_void) -> c_int;

    pub fn IIS_xHEAACEnc_Open(encoder: *mut *mut c_void, config: *mut c_void) -> c_int;
    pub fn IIS_xHEAACEnc_Delete(encoder: *mut c_void) -> c_int;
    pub fn IIS_xHEAACEnc_GetParam(
        encoder: *mut c_void,
        tag: c_int,
        format: c_int,
        data: *mut c_void,
        size: c_int,
    ) -> c_int;
    pub fn IIS_xHEAACEnc_GetAscInfo(encoder: *mut c_void, info: *mut StreamConfig) -> c_int;
    pub fn IIS_xHEAACEnc_GetEncoderState(encoder: *mut c_void, state: *mut c_int) -> c_int;
    pub fn IIS_xHEAACEnc_EncodeFrame(
        encoder: *mut c_void,
        samples: *const f32,
        count: c_int,
        output: *mut u8,
        output_bytes: *mut c_int,
        output_size: c_uint,
        unit: *mut AccessUnit,
    ) -> c_int;
}
