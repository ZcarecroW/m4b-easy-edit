//! A book encoded in parts must sound like one that was encoded in a single run, above all where the parts meet.

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use fdk::Packet;
use fdk::decoder::Decoder;
use m4b::Book;
use m4b::convert::{Conversion, measure};
use m4b::settings::Settings;
use m4b::sound::Format;
use m4b::testing::{Recipe, control, make};

fn decode(config: &[u8], packets: &[Packet]) -> Vec<f32> {
    let mut decoder = Decoder::new(config).unwrap();
    let mut out = Vec::new();
    for packet in packets {
        let (samples, format) = decoder.decode(&packet.data).unwrap();
        out.extend(samples.iter().step_by(usize::from(format.channels)));
    }
    out
}

/// Energy of the difference in windows of `size` samples.
fn difference(a: &[f32], b: &[f32], size: usize) -> Vec<f32> {
    a.chunks(size)
        .zip(b.chunks(size))
        .map(|(a, b)| a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum())
        .collect()
}

fn check(format: Format, kbits: u32, channels: u16) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("book.m4b");
    // three parts of 45 seconds and a rest
    make(&path, &Recipe { seconds: 150.0, channels, kbits: 192, ..Recipe::default() }).unwrap();
    let book = Book::open(&path).unwrap();
    let cancel = AtomicBool::new(false);
    let control = control(&cancel);
    let source = book.source().unwrap();
    let settings = Settings { format, kbits, channels: None, sample_rate: None, loudness: None };
    let plan = settings.plan(source.sound).unwrap();
    let levels = measure(source, channels, &control).unwrap();
    let conversion = Conversion::new(source, plan, Some(&levels)).unwrap();

    let mut joined = Vec::new();
    conversion
        .run(&control, |packet| {
            joined.push(packet);
            Ok(())
        })
        .unwrap();
    let mut reader = source.reader().unwrap();
    let (single, _) = conversion.part(&mut reader, 0, conversion.packets, &control, &|_| {}).unwrap();
    assert_eq!((joined.len(), single.len()), (conversion.packets as usize, conversion.packets as usize));

    let config = &conversion.stream.config;
    let (a, b) = (decode(config, &joined), decode(config, &single));
    let format_delay = {
        let mut decoder = Decoder::new(config).unwrap();
        decoder.decode(&single[0].data).unwrap().1.delay
    };
    // the recording itself, at the same place as in the decoded signals
    let skip = (conversion.stream.delay + format_delay) as usize;
    let (original, _) = conversion.samples(&mut reader, 0, conversion.length as usize).unwrap();
    let original: Vec<f32> = original.into_iter().step_by(usize::from(channels)).collect();
    let window = conversion.stream.sample_rate as usize / 20;
    let of_joined = difference(&original, &a[skip..], window);
    let of_single = difference(&original, &b[skip..], window);
    let apart = difference(&a[skip..], &b[skip..], window);

    // How far away from the original the encoder is anyway, on average and at its worst.
    let usual = of_single.iter().sum::<f32>() / of_single.len() as f32;
    let worst_single = of_single.iter().copied().fold(0.0, f32::max);
    let worst_joined = of_joined.iter().copied().fold(0.0, f32::max);
    let joint = joined.iter().zip(&single).position(|(a, b)| a.data != b.data);
    let _quiet = ONE_AT_A_TIME.lock();
    println!(
        "{format:?} {kbits} {channels} ch: usual error {usual:.5}, worst alone {worst_single:.5}, worst joined {worst_joined:.5}, \
         first difference at packet {joint:?} of {}, largest distance {:.5}",
        single.len(),
        apart.iter().copied().fold(0.0, f32::max)
    );
    assert!(worst_joined <= worst_single * 1.5 + usual, "a joint can be heard");
    let sum: f32 = of_joined.iter().sum();
    assert!(sum <= of_single.iter().sum::<f32>() * 1.05, "the joined one is worse as a whole");
}

#[test]
fn aac_lc() {
    check(Format::AacLc, 64, 1);
}

#[test]
fn aac_lc_stereo_with_another_sample_rate() {
    check(Format::AacLc, 64, 2);
}

#[test]
fn he_aac() {
    check(Format::HeAac, 48, 1);
}

#[test]
fn he_aac_v2() {
    check(Format::HeAac, 32, 2);
}

#[test]
fn xhe_aac_for_speech() {
    check(Format::XheAac, 24, 1);
}

#[test]
fn xhe_aac() {
    check(Format::XheAac, 64, 1);
}
