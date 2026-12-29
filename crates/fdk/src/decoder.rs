//! Reading AAC of every kind with Fraunhofer's decoder in Rust.

use aac::aac_dec::{AacDecoderInstance, ConcealmentMethod, LimiterMode, Param, TransportType};
use aac::common::flags::ACFlags;
use aac::drc_dec::DrcEffectTypeRequest;

use crate::Error;

/// Largest packet the decoder can give: 4096 samples for each of 8 channels.
const LARGEST_FRAME: usize = 4096 * 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lc,
    He,
    HeV2,
    Xhe,
}

/// Properties of the last packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub kind: Kind,
    pub sample_rate: u32,
    pub channels: u16,
    /// Samples per packet and channel.
    pub frame: u32,
    /// Samples by which the output is behind the packets.
    pub delay: u32,
}

pub struct Decoder {
    decoder: AacDecoderInstance,
    output: Vec<f32>,
    format: Option<Format>,
}

impl Decoder {
    /// `config`: the AudioSpecificConfig of the file.
    pub fn new(config: &[u8]) -> Result<Self, Error> {
        if config.is_empty() || config.len() > 512 {
            return Err(Error::Config(format!("{} bytes", config.len())));
        }
        let mut decoder = AacDecoderInstance::new(TransportType::Mp4Raw);
        for parameter in [
            // The samples as they are: no loudness correction, no limiter, no extra frame of delay for repairs.
            Param::PcmLimiterEnable(LimiterMode::Off),
            Param::DrcReferenceLevel(-1),
            Param::UnidrcSetEffect(DrcEffectTypeRequest::Off),
            Param::ConcealMethod(ConcealmentMethod::Noise),
            Param::PcmMaxOutputChannels(8),
        ] {
            decoder.set_param(parameter).map_err(|e| Error::Config(format!("{e:?}")))?;
        }
        decoder.config_raw(config).map_err(|e| Error::Config(format!("{e:?}")))?;
        Ok(Self { decoder, output: vec![0.0; LARGEST_FRAME], format: None })
    }

    /// Interleaved samples of one packet.
    pub fn decode(&mut self, packet: &[u8]) -> Result<(&[f32], Format), Error> {
        let left = self.decoder.fill(packet, packet.len()).map_err(|e| Error::Data(format!("{e:?}")))?;
        if left != 0 {
            return Err(Error::Data(format!("packet of {} bytes is too large", packet.len())));
        }
        let info = self.decoder.decode(&mut self.output).map_err(|(e, _)| Error::Data(format!("{e:?}")))?;
        let flags = info.bs_info.stream_info().map(|s| s.flags).unwrap_or_default();
        let kind = if flags.contains(ACFlags::USAC) {
            Kind::Xhe
        } else if flags.contains(ACFlags::PS_PRESENT) {
            Kind::HeV2
        } else if flags.contains(ACFlags::SBR_PRESENT) {
            Kind::He
        } else {
            Kind::Lc
        };
        let out = info.output_info;
        // HE-AAC in mono always comes out as two equal channels, because a stereo description could still follow.
        let coded = info.bs_info.stream_info().map_or(out.num_channels, |s| s.num_channels);
        let doubled = kind == Kind::He && coded == 1 && out.num_channels == 2;
        if doubled {
            self.keep_first_channel(usize::from(out.frame_size));
        }
        let channels = if doubled { 1 } else { out.num_channels };
        let format = Format {
            kind,
            sample_rate: out.sampling_rate,
            channels: u16::from(channels),
            frame: u32::from(out.frame_size),
            delay: out.output_delay,
        };
        let samples = usize::from(out.frame_size) * usize::from(channels);
        let samples = self.output.get(..samples).ok_or_else(|| Error::Data("too many samples".into()))?;
        self.format = Some(format);
        Ok((samples, format))
    }

    /// Takes the next samples out of the decoder without a packet (`delay` of them are the end of the recording).
    pub fn drain(&mut self) -> Result<&[f32], Error> {
        let info = self.decoder.drain(&mut self.output).map_err(|(e, _)| Error::Data(format!("{e:?}")))?;
        let mut channels = usize::from(info.num_channels);
        if channels == 2 && self.format.is_some_and(|f| f.channels == 1) {
            self.keep_first_channel(usize::from(info.frame_size));
            channels = 1;
        }
        let samples = usize::from(info.frame_size) * channels;
        self.output.get(..samples).ok_or_else(|| Error::Data("too many samples".into()))
    }

    fn keep_first_channel(&mut self, frame: usize) {
        for i in 0..frame.min(self.output.len() / 2) {
            self.output[i] = self.output[2 * i];
        }
    }

    pub fn format(&self) -> Option<Format> {
        self.format
    }
}
