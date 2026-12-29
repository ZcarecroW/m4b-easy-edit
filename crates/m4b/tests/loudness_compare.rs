//! The app measures loudness once, with the `ebur128` library, and hands the result to the xHE-AAC encoder, which has a
//! meter of its own. That is right if the library is exact and if both mean the same by their numbers.

use ebur128::{EbuR128, Mode};

/// The reference tone of the EBU (Tech 3341): 997 Hz at -20 dBFS in both channels is -20.0 LUFS.
#[test]
fn the_library_is_exact() {
    for rate in [22_050u32, 44_100, 48_000] {
        let tone = |i: u32| 0.1 * (i as f32 / rate as f32 * 997.0 * std::f32::consts::TAU).sin();
        let pcm: Vec<f32> = (0..rate * 5).flat_map(|i| [tone(i); 2]).collect();
        let mut meter = EbuR128::new(2, rate, Mode::I).unwrap();
        meter.add_frames_f32(&pcm).unwrap();
        let measured = meter.loudness_global().unwrap();
        assert!((measured + 20.0).abs() < 0.05, "{rate} Hz: {measured}");
    }
}

fn recording(rate: u32, channels: usize) -> Vec<f32> {
    let mut noise = 1u32;
    let mut out = Vec::new();
    for i in 0..rate as usize * 20 {
        let t = i as f32 / rate as f32;
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let level = 0.02 + 0.3 * ((t * 0.7).sin().abs() * (t * 4.0).sin().abs());
        let tone = (t * std::f32::consts::TAU * (180.0 + 40.0 * (t * 0.9).sin())).sin();
        let sample = level * (0.8 * tone + 0.2 * ((noise >> 16) as f32 / 32768.0 - 1.0));
        for channel in 0..channels {
            out.push(sample * (1.0 - 0.3 * channel as f32));
        }
    }
    out
}

/// Weighting, sum of the channels, position of the blocks: a misunderstanding there would show as 0.7, 3 or 6 dB. Less than
/// half a decibel is the encoder's own meter: it reads 0.1 dB too low at 44.1 kHz and up to 0.3 dB too low at 48 kHz.
#[test]
fn the_encoder_means_the_same() {
    for (rate, channels) in [(44_100u32, 1usize), (48_000, 2)] {
        let pcm = recording(rate, channels);
        let mut theirs = fdk::LoudnessMeter::new(rate, channels as u16).unwrap();
        theirs.measure(&pcm).unwrap();
        let theirs = theirs.finish().unwrap();

        let mut ours = EbuR128::new(channels as u32, rate, Mode::I | Mode::LRA | Mode::M).unwrap();
        let mut curve = Vec::new();
        for block in pcm.chunks_exact(rate as usize / 10 * channels) {
            ours.add_frames_f32(block).unwrap();
            curve.push(ours.loudness_window(100).unwrap() as f32);
        }
        let integrated = ours.loudness_global().unwrap() as f32;
        let range = ours.loudness_range().unwrap() as f32;
        let blocks = theirs.curve.iter().zip(&curve).skip(4);
        let apart: Vec<f32> = blocks.map(|(theirs, ours)| (theirs - ours).abs()).collect();
        let average = apart.iter().sum::<f32>() / apart.len() as f32;
        println!("{rate}/{channels}: {} / {integrated}, range {} / {range}", theirs.integrated, theirs.range);
        println!("   the blocks differ by {average} dB on average");
        assert!((theirs.integrated - integrated).abs() < 0.5);
        assert!(average < 0.5);
        assert!((theirs.range - range).abs() < 1.5);
    }
}
