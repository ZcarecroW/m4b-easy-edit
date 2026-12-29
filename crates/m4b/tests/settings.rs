//! Whatever can be chosen has to work: with recordings of every sample rate, in mono and stereo.

use std::path::Path;

use m4b::convert::{Conversion, Source, measure};
use m4b::level::Levels;
use m4b::settings::{Settings, bitrates, sample_rates, steps};
use m4b::sound::Format;
use m4b::testing::{Recipe, control, make};
use m4b::{Book, Error};

const FORMATS: [Format; 3] = [Format::AacLc, Format::HeAac, Format::XheAac];

fn book(folder: &Path, sample_rate: u32, channels: u16) -> Book {
    let path = folder.join(format!("{sample_rate} {channels}.m4b"));
    make(&path, &Recipe { seconds: 3.0, sample_rate, channels, kbits: 48, ..Recipe::default() }).unwrap();
    Book::open(&path).unwrap()
}

fn levels(source: Source, channels: u16) -> Levels {
    measure(source, channels, &control(&Default::default())).unwrap()
}

#[test]
fn every_choice_is_accepted_by_its_encoder() {
    let folder = tempfile::tempdir().unwrap();
    let mut tried = 0;
    let mut refused = Vec::new();
    for original in [22_050, 24_000, 32_000, 44_100, 48_000] {
        let book = book(folder.path(), original, 2);
        let source = book.source().unwrap();
        for format in FORMATS {
            for channels in [1, 2] {
                let levels = levels(source, channels);
                let offered = bitrates(format, original, channels);
                assert!(
                    steps(format, channels).iter().all(|k| offered.contains(k)),
                    "{format:?} {channels}: {offered:?}"
                );
                for kbits in offered {
                    let settings = Settings {
                        format,
                        kbits,
                        channels: Some(channels),
                        sample_rate: None,
                        loudness: None,
                    };
                    let automatic = settings.plan(source.sound).unwrap();
                    let rates = sample_rates(automatic.format, original, channels, kbits);
                    assert!(rates.contains(&automatic.sample_rate), "{automatic:?}: {rates:?}");
                    for rate in rates {
                        let settings = Settings { sample_rate: Some(rate), ..settings };
                        let plan = settings.plan(source.sound).unwrap();
                        if let Err(e) = Conversion::new(source, plan, Some(&levels)) {
                            refused.push(format!("{original} Hz -> {plan:?}: {e}"));
                        }
                        tried += 1;
                    }
                }
            }
        }
    }
    println!("{tried} combinations");
    assert!(refused.is_empty(), "{}", refused.join("\n"));
    assert!(tried > 500);
}

#[test]
fn automatic_choices() {
    let folder = tempfile::tempdir().unwrap();
    let stereo = book(folder.path(), 44_100, 2);
    let mono = book(folder.path(), 22_050, 1);
    let plan = |book: &Book, format, kbits, channels| {
        let settings = Settings { format, kbits, channels, sample_rate: None, loudness: None };
        settings.plan(book.source().unwrap().sound).map(|p| (p.format, p.channels, p.sample_rate))
    };
    // the original's sample rate wherever it suits
    assert_eq!(plan(&stereo, Format::AacLc, 128, None).unwrap(), (Format::AacLc, 2, 44_100));
    // fewer bits, less treble: better than artefacts
    assert_eq!(plan(&stereo, Format::AacLc, 48, Some(1)).unwrap(), (Format::AacLc, 1, 32_000));
    // stereo at low rates is described, not stored
    assert_eq!(plan(&stereo, Format::HeAac, 32, None).unwrap(), (Format::HeAacV2, 2, 44_100));
    assert_eq!(plan(&stereo, Format::HeAac, 48, None).unwrap(), (Format::HeAac, 2, 44_100));
    // never more than the original has, unless the format needs it
    assert_eq!(plan(&mono, Format::AacLc, 64, None).unwrap(), (Format::AacLc, 1, 22_050));
    assert_eq!(plan(&mono, Format::HeAac, 32, None).unwrap(), (Format::HeAac, 1, 44_100));
    assert_eq!(plan(&mono, Format::XheAac, 24, None).unwrap(), (Format::XheAac, 1, 44_100));

    assert!(matches!(plan(&stereo, Format::AacLc, 57, None), Err(Error::Settings(_))));
    assert!(matches!(plan(&stereo, Format::Alac, 64, None), Err(Error::Settings(_))));
    let settings =
        Settings { sample_rate: Some(8_000), ..Settings::suggested(stereo.source().unwrap().sound) };
    assert!(matches!(settings.plan(stereo.source().unwrap().sound), Err(Error::Settings(_))));
}
