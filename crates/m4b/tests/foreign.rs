//! The same questions to a program that was not made here: FFmpeg reads what the app writes, and the app reads what FFmpeg
//! writes. Runs where `M4B_FFMPEG` names the folder with ffmpeg and ffprobe (the CI does that), and is skipped elsewhere.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use m4b::convert::{Conversion, measure};
use m4b::mp4::Codec;
use m4b::save::{Changes, save};
use m4b::settings::Settings;
use m4b::sound::Format;
use m4b::testing::{Recipe, control, make};
use m4b::{Book, Details, Error};

fn tool(name: &str) -> Option<Command> {
    let folder = std::env::var_os("M4B_FFMPEG").or_else(|| {
        eprintln!("skipped: M4B_FFMPEG is not set");
        None
    })?;
    Some(Command::new(PathBuf::from(folder).join(name)))
}

/// FFmpeg from version 8 on. Older ones do not know xHE-AAC, and they take the run-up of HE-AAC off twice.
fn is_new() -> bool {
    let output = tool("ffmpeg").unwrap().arg("-version").output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let version = text.split_whitespace().nth(2).unwrap_or_default();
    // a number like 6.1.1-3ubuntu5; builds between two versions have names like N-119000-g… and are newer
    version.split('.').next().and_then(|major| major.parse::<u32>().ok()).is_none_or(|major| major >= 8)
}

/// Everything ffprobe knows, as "section.key=value" lines.
fn probe(path: &Path) -> Option<String> {
    let mut ffprobe = tool("ffprobe")?;
    ffprobe.args(["-v", "error", "-of", "flat", "-show_format", "-show_streams", "-show_chapters"]).arg(path);
    let output = ffprobe.output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(String::from_utf8(output.stdout).unwrap())
}

/// The first channel as FFmpeg decodes it, at 44.1 kHz.
fn hear(path: &Path) -> Vec<f32> {
    let mut ffmpeg = tool("ffmpeg").unwrap();
    ffmpeg.args(["-v", "error", "-i"]).arg(path).args([
        "-map",
        "0:a:0",
        "-af",
        "pan=mono|c0=c0",
        "-ar",
        "44100",
        "-f",
        "f32le",
        "-",
    ]);
    let output = ffmpeg.output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// The offset without what is a mistake of an old FFmpeg.
fn corrected(offset: isize, run_up: u32) -> isize {
    if offset < -2 && !is_new() { offset + run_up as isize } else { offset }
}

/// Offset at which `b` fits best to `a`, and how well.
fn find(a: &[f32], b: &[f32], reach: isize) -> (isize, f32) {
    let piece = &a[44_100..44_100 * 4];
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    let own = energy(piece);
    (-reach..=reach)
        .step_by(1)
        .map(|offset| {
            let other = &b[(44_100 + offset) as usize..][..piece.len()];
            let product: f32 = piece.iter().zip(other).map(|(a, b)| a * b).sum();
            (offset, product / (own * energy(other)).sqrt().max(1e-9))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
}

#[test]
fn ffmpeg_understands_the_new_files() {
    if tool("ffmpeg").is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    let recipe = Recipe {
        details: Details {
            series: "Die Bücher".into(),
            part: "3".into(),
            publisher: "Verlag".into(),
            description: "Ein Buch über Bücher.\nMit zwei Zeilen.".into(),
            ..Recipe::default().details
        },
        ..Recipe::default()
    };
    let spoken: Vec<f32> = make(&original, &recipe).unwrap().into_iter().step_by(2).collect();
    let book = Book::open(&original).unwrap();
    let cancel = AtomicBool::new(false);

    for (format, kbits, channels, profile) in [
        (Format::AacLc, 96, 2, "LC"),
        (Format::AacLc, 48, 1, "LC"),
        (Format::HeAac, 48, 1, "HE-AAC"),
        (Format::HeAac, 32, 2, "HE-AACv2"),
        // FFmpeg 8.0 can decode xHE-AAC only in mono and only from 40 kbit/s on: below, speech has a coding of its own
        // that is "not yet implemented" there
        (Format::XheAac, 40, 1, "xHE-AAC"),
        (Format::XheAac, 64, 1, "xHE-AAC"),
    ] {
        let name = format!("{format:?} {kbits} {channels}");
        if format == Format::XheAac && !is_new() {
            println!("{name}: skipped, this FFmpeg is too old");
            continue;
        }
        let source = book.source().unwrap();
        let settings =
            Settings { format, kbits, channels: Some(channels), sample_rate: None, loudness: None };
        let plan = settings.plan(source.sound).unwrap();
        let levels = measure(source, channels, &control(&cancel)).unwrap();
        let sound = Conversion::new(source, plan, Some(&levels)).unwrap();
        let run_up = sound.stream.delay;
        let target = folder.path().join(format!("{name}.m4b"));
        let changes = Changes { sound: Some(sound), ..Changes::default() };
        save(&book, &changes, folder.path(), "M4B Easy Edit", &control(&cancel))
            .unwrap()
            .name(&target, false)
            .unwrap();

        let about = probe(&target).unwrap();
        let has = |line: &str| assert!(about.contains(line), "{name}: no {line} in\n{about}");
        has("codec_name=\"aac\"");
        has(&format!("profile=\"{profile}\""));
        has(&format!("sample_rate=\"{}\"", plan.sample_rate));
        has("format.duration=\"12.000000\"");
        has("format.probe_score=100");
        for tag in [
            "title=\"Der Ärger mit den Büchern\"",
            "artist=\"Jörg Müller\"",
            "album_artist=\"Jörg Müller\"",
            "composer=\"Änne Groß\"",
            "genre=\"Audiobook\"",
            "date=\"2024\"",
            "SERIES=\"Die Bücher\"",
            "SERIES_PART=\"3\"",
            "PUBLISHER=\"Verlag\"",
            "media_type=\"2\"",
            "encoder=\"M4B Easy Edit\"",
            "description=\"Ein Buch über Bücher.",
        ] {
            has(&format!("format.tags.{tag}"));
        }
        for (i, title) in ["Vorwort", "Kapitel 1 – Größe", "Epilog"].iter().enumerate() {
            has(&format!("chapters.chapter.{i}.tags.title=\"{title}\""));
        }
        has("chapters.chapter.1.start_time=\"4.000000\"");
        has("chapters.chapter.1.end_time=\"9.000000\"");

        // stereo is made anew from a description in HE-AAC v2 and in xHE-AAC at low rates, so only the timing counts
        let heard = hear(&target);
        let (offset, alike) = find(&spoken, &heard, 6000);
        let offset = corrected(offset, run_up);
        println!("{name}: FFmpeg hears it {offset} samples later, {alike:.3} alike, {} samples", heard.len());
        // FFmpeg does not take back the 962 samples of delay in the upper half of HE-AAC (22 ms), others do
        assert!(offset.abs() <= if format == Format::AacLc { 2 } else { 1100 }, "{name}: {offset}");
        assert!(alike > 0.85, "{name}: {alike}");
        assert!(
            heard.len().abs_diff(spoken.len()) <= if is_new() { 2048 } else { 8192 },
            "{name}: {} samples",
            heard.len()
        );
    }
}

#[test]
fn the_app_understands_files_of_ffmpeg() {
    if tool("ffmpeg").is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    let spoken: Vec<f32> = make(&original, &Recipe::default()).unwrap().into_iter().step_by(2).collect();
    let cancel = AtomicBool::new(false);
    let make_with = |name: &str, args: &[&str]| {
        let target = folder.path().join(name);
        let mut ffmpeg = tool("ffmpeg").unwrap();
        ffmpeg.args(["-v", "error", "-y", "-i"]).arg(&original).args([
            "-map",
            "0:a",
            "-map_metadata",
            "0",
            "-map_chapters",
            "0",
        ]);
        let output = ffmpeg.args(args).arg(&target).output().unwrap();
        assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        target
    };
    for (name, args, format, channels) in [
        ("aac.m4b", &["-c:a", "aac", "-b:a", "96k", "-f", "ipod"][..], Format::AacLc, 2),
        (
            "mono22.m4b",
            &["-c:a", "aac", "-b:a", "48k", "-ac", "1", "-ar", "22050", "-f", "ipod"],
            Format::AacLc,
            1,
        ),
        ("faststart.m4b", &["-c:a", "aac", "-movflags", "+faststart", "-f", "ipod"], Format::AacLc, 2),
        ("no-list.m4b", &["-c:a", "aac", "-movflags", "+disable_chpl", "-f", "ipod"], Format::AacLc, 2),
        ("surround.m4b", &["-c:a", "aac", "-ac", "6", "-f", "ipod"], Format::AacLc, 6),
        ("alac.m4b", &["-c:a", "alac", "-f", "ipod"], Format::Alac, 2),
        ("alac24.m4b", &["-c:a", "alac", "-sample_fmt", "s32p", "-f", "ipod"], Format::Alac, 2),
        ("mp3.m4b", &["-c:a", "libmp3lame", "-b:a", "128k", "-f", "mp4"], Format::Mp3, 2),
        ("flac.m4b", &["-c:a", "flac", "-sample_fmt", "s16", "-strict", "-2", "-f", "mp4"], Format::Flac, 2),
        ("quicktime.m4b", &["-c:a", "aac", "-f", "mov"], Format::AacLc, 2),
    ] {
        let path = make_with(name, args);
        let book = Book::open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let source = book.source().unwrap();
        assert_eq!((source.sound.format, source.sound.channels), (format, channels), "{name}");
        assert_eq!(book.chapters, Recipe::default().chapters, "{name}");
        assert!(book.duration_ms.abs_diff(12_000) < 40, "{name}: {} ms", book.duration_ms);
        if name != "quicktime.m4b" {
            assert_eq!(book.details.title, "Der Ärger mit den Büchern", "{name}");
            assert_eq!(book.details.narrator, "Änne Groß", "{name}");
        }

        // and further on to HE-AAC, measured by ear of FFmpeg again
        let settings = Settings { channels: Some(1), kbits: 48, ..Settings::suggested(source.sound) };
        let plan = settings.plan(source.sound).unwrap();
        let sound = Conversion::new(source, plan, None).unwrap();
        let run_up = sound.stream.delay;
        let changes = Changes { sound: Some(sound), ..Changes::default() };
        let target = folder.path().join(format!("new-{name}"));
        let finished = save(&book, &changes, folder.path(), "M4B Easy Edit", &control(&cancel)).unwrap();
        assert_eq!(finished.damaged, 0, "{name}");
        finished.name(&target, false).unwrap();
        let (offset, alike) = find(&spoken, &hear(&target), 4500);
        let offset = corrected(offset, run_up);
        println!("{name} -> HE-AAC: {offset} samples later, {alike:.3} alike");
        // MP3 has a delay of its own that nothing in the file mentions
        assert!((0..=if format == Format::Mp3 { 2300 } else { 1100 }).contains(&offset), "{name}: {offset}");
        assert!(alike > 0.9, "{name}: {alike}");
    }

    // FLAC with 32 bits (24 from an old FFmpeg): the decoder (Symphonia 0.6.1) panics at most packets of it. That must
    // neither end the program nor give a book full of holes.
    let path = make_with("flac32.m4b", &["-c:a", "flac", "-sample_fmt", "s32", "-strict", "-2", "-f", "mp4"]);
    let book = Book::open(&path).unwrap();
    let read = book.source().and_then(|s| s.reader()?.read(0, s.sound.length as usize));
    assert!(match read {
        Err(error) => matches!(error, Error::Damaged(_)),
        Ok(piece) => piece.damaged == 0,
    });

    // formats nobody here can decode: readable, details can be changed, no conversion
    let path = make_with("opus.m4b", &["-c:a", "libopus", "-b:a", "64k", "-f", "mp4"]);
    let book = Book::open(&path).unwrap();
    assert_eq!(book.codec, Codec::Other("Opus".into()));
    assert!(matches!(book.source(), Err(Error::UnknownFormat(_))));
    assert!(book.duration_ms.abs_diff(12_000) < 40);
    let details = Details { title: "Neu".into(), ..book.details.clone() };
    let changes = Changes { details: Some(details), ..Changes::default() };
    let target = folder.path().join("new-opus.m4b");
    save(&book, &changes, folder.path(), "test", &control(&cancel)).unwrap().name(&target, false).unwrap();
    assert!(probe(&target).unwrap().contains("format.tags.title=\"Neu\""));
    assert_eq!(hear(&path), hear(&target));
}
