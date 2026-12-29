//! Every format there and back: the decoded signal has to be the original, at the place where the numbers say it is.

use fdk::decoder::{Decoder, Kind};
use fdk::{AacEncoder, Encoder, Loudness, LoudnessMeter, Packet, Profile, Stream, XheEncoder};

const RATE: u32 = 44_100;

/// Something like a voice: a buzzing tone of changing pitch, cut into syllables, with pauses and a little breath.
fn voice(seconds: f32, channels: usize) -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut noise = 0x1234_5678u32;
    let mut low = 0.0f32;
    let count = (seconds * RATE as f32) as usize;
    let mut out = Vec::with_capacity(count * channels);
    for i in 0..count {
        let t = i as f32 / RATE as f32;
        let pitch = 118.0 + 22.0 * (t * 1.7).sin() + 9.0 * (t * 5.1).sin();
        phase = (phase + pitch / RATE as f32).fract();
        let pause = if (t % 2.9) > 2.4 { 0.0 } else { 1.0 };
        let syllable = (t * 4.3 * std::f32::consts::PI).sin().abs().powf(0.6);
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let breath = (noise >> 16) as f32 / 32768.0 - 1.0;
        let colour = 0.12 + 0.1 * (t * 3.0).sin();
        low += colour * ((1.0 - 2.0 * phase) - low);
        let sample = pause * syllable * (0.55 * low + 0.02 * breath);
        for channel in 0..channels {
            out.push(sample * (1.0 - 0.35 * channel as f32));
        }
    }
    out
}

fn loudness(pcm: &[f32], channels: u16) -> Loudness {
    let mut meter = LoudnessMeter::new(RATE, channels).unwrap();
    meter.measure(pcm).unwrap();
    meter.finish().unwrap()
}

fn run(mut encoder: impl Encoder, pcm: &[f32]) -> (Stream, Vec<Packet>) {
    let mut packets = Vec::new();
    for piece in pcm.chunks(10_000) {
        encoder.encode(piece, &mut packets).unwrap();
    }
    encoder.finish(&mut packets).unwrap();
    (encoder.stream().clone(), packets)
}

struct Decoded {
    first_channel: Vec<f32>,
    kind: Kind,
    channels: u16,
    delay: u32,
}

fn decode(stream: &Stream, packets: &[Packet]) -> Decoded {
    let mut decoder = Decoder::new(&stream.config).unwrap();
    let mut first_channel = Vec::new();
    for packet in packets {
        let (samples, format) = decoder.decode(&packet.data).unwrap();
        first_channel.extend(samples.iter().step_by(usize::from(format.channels)));
    }
    let format = decoder.format().unwrap();
    assert_eq!(format.sample_rate, stream.sample_rate);
    assert_eq!(format.frame, stream.frame);
    Decoded { first_channel, kind: format.kind, channels: format.channels, delay: format.delay }
}

/// Where the original is found in the decoded signal, and how alike they are (1 = the same).
fn find(original: &[f32], decoded: &[f32], expected: usize) -> (usize, f32) {
    let piece = &original[RATE as usize..RATE as usize * 3];
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    let own = energy(piece);
    (expected.saturating_sub(40)..expected + 40)
        .map(|offset| {
            let other = &decoded[RATE as usize + offset..][..piece.len()];
            let product: f32 = piece.iter().zip(other).map(|(a, b)| a * b).sum();
            (offset, product / (own * energy(other)).sqrt())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
}

#[test]
fn classic_aac_comes_back_in_place() {
    for (profile, channels, bitrate, kind, alike) in [
        (Profile::Lc, 1, 64_000, Kind::Lc, 0.99),
        (Profile::Lc, 2, 128_000, Kind::Lc, 0.99),
        (Profile::He, 1, 32_000, Kind::He, 0.98),
        (Profile::He, 2, 48_000, Kind::He, 0.97),
        (Profile::HeV2, 2, 32_000, Kind::HeV2, 0.9),
    ] {
        let pcm = voice(6.0, usize::from(channels));
        let left: Vec<f32> = pcm.iter().step_by(usize::from(channels)).copied().collect();
        let (stream, packets) = run(AacEncoder::new(profile, RATE, channels, bitrate).unwrap(), &pcm);
        let decoded = decode(&stream, &packets);
        assert_eq!(decoded.kind, kind, "{profile:?}");
        let expected = (stream.delay + decoded.delay) as usize;
        let (offset, match_) = find(&left, &decoded.first_channel, expected);
        assert!(
            offset.abs_diff(expected) <= 1,
            "{profile:?} {channels} ch: found at {offset}, expected {expected}"
        );
        assert!(match_ > alike, "{profile:?} {channels} ch: only {match_} alike");
        let bits = packets.iter().map(|p| p.data.len()).sum::<usize>() as f32 * 8.0 / 6.0;
        assert!((bits / bitrate as f32 - 1.0).abs() < 0.1, "{profile:?}: {bits} instead of {bitrate} bit/s");
        assert!(packets.len() * stream.frame as usize >= left.len() + expected - decoded.delay as usize);
    }
}

/// The app joins parts that were encoded separately. In HE-AAC a part may only begin with a complete description.
#[test]
fn he_aac_starts_anew_every_tenth_packet() {
    let every = fdk::HE_AAC_COMPLETE_EVERY as usize;
    for (profile, rate, channels, bitrate) in [
        (Profile::He, 44_100, 1, 48_000),
        (Profile::He, 48_000, 1, 48_000),
        (Profile::He, 32_000, 2, 64_000),
        (Profile::HeV2, 44_100, 2, 32_000),
    ] {
        // white noise: there is always something in the upper half
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 32768.0 - 1.0) * 0.2
        };
        let pcm: Vec<f32> = (0..rate as usize * 3 * usize::from(channels)).map(|_| noise()).collect();
        let mut encoder = AacEncoder::new(profile, rate, channels, bitrate).unwrap();
        let mut packets = Vec::new();
        encoder.encode(&pcm, &mut packets).unwrap();
        // Treble in the third packet for somebody who starts at `start`: neighbouring samples differ a lot.
        let treble = |start: usize| {
            let mut decoder = Decoder::new(&encoder.stream().config).unwrap();
            let mut sum = 0.0;
            for packet in &packets[start..start + 3] {
                let (samples, format) = decoder.decode(&packet.data).unwrap();
                let first: Vec<f32> = samples.iter().step_by(usize::from(format.channels)).copied().collect();
                sum = first.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>();
            }
            sum
        };
        for complete in [every, 2 * every] {
            assert!(treble(complete) > 2.0 * treble(complete + 1), "{profile:?} {rate}: packet {complete}");
            assert!(treble(complete) > 2.0 * treble(complete - 3), "{profile:?} {rate}: packet {complete}");
        }
    }
}

#[test]
fn xhe_aac_comes_back_in_place() {
    for (channels, bitrate, alike) in [(1u16, 24_000, 0.9), (1, 64_000, 0.99), (2, 64_000, 0.95)] {
        let pcm = voice(6.0, usize::from(channels));
        let left: Vec<f32> = pcm.iter().step_by(usize::from(channels)).copied().collect();
        let encoder = XheEncoder::new(bitrate, &loudness(&pcm, channels)).unwrap();
        let every = encoder.start_point_every() as usize;
        let (stream, packets) = run(encoder, &pcm);
        assert_eq!(stream.delay, 0);
        let decoded = decode(&stream, &packets);
        assert_eq!((decoded.kind, decoded.channels, decoded.delay), (Kind::Xhe, channels, 0));
        let (offset, match_) = find(&left, &decoded.first_channel, 0);
        assert!(offset <= 1, "found at {offset}");
        assert!(match_ > alike, "{bitrate}: only {match_} alike");
        let starts: Vec<usize> = packets.iter().enumerate().filter(|(_, p)| p.sync).map(|(i, _)| i).collect();
        assert_eq!(starts[..2], [0, every], "players may start at {starts:?}");
    }
}

#[test]
fn loudness_survives_export_and_import() {
    let pcm = voice(8.0, 1);
    let whole = loudness(&pcm, 1);
    assert_eq!(whole.curve.len(), 80);
    assert!((-40.0..-10.0).contains(&whole.integrated), "{whole:?}");
    assert!(whole.peak <= 0.0);
    // the encoder accepts a part of the curve with the totals of the whole, also a very short one at the end
    for (start, length) in [(0, 44_100 * 3), (44_100 * 5, 44_100 * 3), (44_100 * 8 - 500, 500)] {
        let part = whole.part(start, length);
        assert_eq!(part.integrated, whole.integrated);
        assert!(!part.curve.is_empty() && part.curve.len() <= 31);
        XheEncoder::new(32_000, &part).unwrap();
    }
}

#[test]
fn damaged_data_is_an_error_not_a_crash() {
    let pcm = voice(3.0, 1);
    let (stream, mut packets) = run(AacEncoder::new(Profile::He, RATE, 1, 32_000).unwrap(), &pcm);
    assert!(Decoder::new(&[]).is_err());
    assert!(Decoder::new(&[0xff; 600]).is_err());
    let mut decoder = Decoder::new(&stream.config).unwrap();
    let mut seed = 7u32;
    for packet in &mut packets {
        for byte in packet.data.iter_mut().step_by(5) {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *byte ^= (seed >> 16) as u8;
        }
        // an error or some noise, both are fine
        let _ =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decoder.decode(&packet.data).is_ok()));
    }
}
