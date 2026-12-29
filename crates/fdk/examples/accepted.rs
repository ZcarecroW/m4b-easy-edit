//! Prints which bitrates the encoders accept, per format, channels and sample rate:
//! `cargo run --manifest-path src-tauri/Cargo.toml -p fdk --example accepted`
//! The tables in crates/m4b/src/settings.rs come from here and from the recommendations in aacenc_lib.h.

use fdk::{AacEncoder, Encoder, Loudness, Profile, XheEncoder};

fn main() {
    let rates = [16_000, 22_050, 24_000, 32_000, 44_100, 48_000];
    let kbits = [8, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    let row = |name: &str, channels: u16, rate: u32, open: &dyn Fn(u32) -> Option<String>| {
        let accepted: Vec<String> =
            kbits.iter().filter_map(|k| Some(format!("{k}{}", open(k * 1000)?))).collect();
        println!("{name:<4} {channels} ch {rate:>6} Hz: {}", accepted.join(" "));
    };
    for (name, profile, channels) in [
        ("LC", Profile::Lc, 1),
        ("LC", Profile::Lc, 2),
        ("HE", Profile::He, 1),
        ("HE", Profile::He, 2),
        ("HEv2", Profile::HeV2, 2),
    ] {
        for rate in rates {
            row(name, channels, rate, &|bitrate| {
                AacEncoder::new(profile, rate, channels, bitrate).ok().map(|_| String::new())
            });
        }
    }
    for channels in [1, 2] {
        for rate in rates {
            row("xHE", channels, rate, &|bitrate| {
                let curve = vec![-20.0; 50];
                let loudness = Loudness {
                    integrated: -20.0,
                    peak: -3.0,
                    range: 5.0,
                    channels,
                    sample_rate: rate,
                    curve,
                };
                let encoder = XheEncoder::new(bitrate, &loudness).ok()?;
                let stream = encoder.stream();
                Some(if stream.sample_rate == rate {
                    String::new()
                } else {
                    format!("->{}", stream.sample_rate)
                })
            });
        }
    }
}
