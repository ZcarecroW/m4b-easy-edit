//! From one book to another: does it still say the same, at the same moment?

use std::path::Path;
use std::sync::atomic::AtomicBool;

use m4b::convert::{Conversion, measure};
use m4b::mp4::Codec;
use m4b::save::{Changes, save};
use m4b::settings::Settings;
use m4b::sound::Format;
use m4b::testing::{Recipe, control, cover, make};
use m4b::{Book, Chapter, Details, preview};

fn settings(format: Format, kbits: u32, channels: u16) -> Settings {
    Settings { format, kbits, channels: Some(channels), sample_rate: None, loudness: None }
}

fn convert(book: &Book, settings: Settings, target: &Path) -> Book {
    let cancel = AtomicBool::new(false);
    let control = control(&cancel);
    let source = book.source().unwrap();
    let plan = settings.plan(source.sound).unwrap();
    let levels = (plan.format == Format::XheAac || plan.loudness.is_some())
        .then(|| measure(source, plan.channels, &control).unwrap());
    let conversion = Conversion::new(source, plan, levels.as_ref()).unwrap();
    let changes = Changes { sound: Some(conversion), ..Changes::default() };
    let finished = save(book, &changes, target.parent().unwrap(), "M4B Easy Edit", &control).unwrap();
    assert_eq!(finished.damaged, 0);
    finished.name(target, false).unwrap();
    Book::open(target).unwrap()
}

/// All samples of the first channel.
fn listen(book: &Book) -> Vec<f32> {
    let source = book.source().unwrap();
    let piece = source.reader().unwrap().read(0, source.sound.length as usize).unwrap();
    assert_eq!(piece.damaged, 0);
    piece.samples.into_iter().step_by(usize::from(source.sound.channels)).collect()
}

fn alike(a: &[f32], b: &[f32]) -> f32 {
    let (mut product, mut first, mut second) = (0f64, 0f64, 0f64);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (f64::from(*a), f64::from(*b));
        product += a * b;
        first += a * a;
        second += b * b;
    }
    (product / (first * second).sqrt().max(1e-12)) as f32
}

#[test]
fn every_format_says_the_same_at_the_same_moment() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    make(&original, &Recipe::default()).unwrap();
    let book = Book::open(&original).unwrap();
    assert_eq!(book.chapters, Recipe::default().chapters);
    assert_eq!(book.details, Recipe::default().details);
    assert_eq!(book.cover(), Some(cover()));
    assert_eq!(book.duration_ms, 12_000);
    let before = listen(&book);

    for (format, kbits, channels, becomes, least) in [
        (Format::AacLc, 64, 2, Format::AacLc, 0.98),
        (Format::AacLc, 96, 1, Format::AacLc, 0.99),
        (Format::HeAac, 48, 1, Format::HeAac, 0.97),
        (Format::HeAac, 64, 2, Format::HeAac, 0.97),
        (Format::HeAac, 32, 2, Format::HeAacV2, 0.9),
        (Format::XheAac, 48, 1, Format::XheAac, 0.98),
        (Format::XheAac, 24, 1, Format::XheAac, 0.9),
        (Format::XheAac, 64, 2, Format::XheAac, 0.95),
    ] {
        let name = format!("{format:?} {kbits} {channels}");
        let new =
            convert(&book, settings(format, kbits, channels), &folder.path().join(format!("{name}.m4b")));
        let sound = new.sound.clone().unwrap();
        assert_eq!((sound.format, sound.channels), (becomes, channels), "{name}");
        assert_eq!(
            (&new.chapters, &new.details, new.cover()),
            (&book.chapters, &book.details, book.cover()),
            "{name}"
        );
        assert_eq!(new.duration_ms, 12_000, "{name}");
        assert!(new.kbits().abs_diff(kbits) * 100 <= kbits * 9, "{name}: {} kbit/s", new.kbits());
        let after = listen(&new);
        if sound.sample_rate == 44_100 {
            assert_eq!(after.len(), before.len(), "{name}");
            let alike = alike(&before, &after);
            assert!(alike > least, "{name}: {alike}");
        } else {
            assert_eq!((format, kbits, sound.sample_rate), (Format::AacLc, 64, 32_000));
        }
    }
}

/// Older programs do not mention the upper half of HE-AAC: their files claim to be AAC-LC with half the sample rate, and
/// only the decoder finds out.
#[test]
fn he_aac_that_says_nothing_is_recognized() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    make(&original, &Recipe::default()).unwrap();
    let book = Book::open(&original).unwrap();
    for (kbits, channels, format) in
        [(48, 1, Format::HeAac), (64, 2, Format::HeAac), (32, 2, Format::HeAacV2)]
    {
        let path = folder.path().join(format!("{kbits}-{channels}.m4b"));
        let honest = convert(&book, settings(Format::HeAac, kbits, channels), &path);
        let Codec::Aac(description) = &honest.codec else { panic!("{:?}", honest.codec) };
        let mut file = std::fs::read(&path).unwrap();
        let at = file.windows(description.len()).position(|bytes| bytes == description).unwrap();
        // The first two bytes describe the lower half, everything else is the hint.
        file[at + 2..at + description.len()].fill(0);
        let silent = folder.path().join(format!("silent-{kbits}-{channels}.m4b"));
        std::fs::write(&silent, file).unwrap();

        let silent = Book::open(&silent).unwrap();
        let (sound, wanted) = (silent.sound.clone().unwrap(), honest.sound.clone().unwrap());
        assert_eq!((sound.format, sound.sample_rate, sound.channels), (format, 44_100, channels));
        assert_eq!(sound.length, wanted.length);
        assert!(alike(&listen(&silent), &listen(&honest)) > 0.999, "{kbits} {channels}");
        // and once more, into another format
        let new = convert(
            &silent,
            settings(Format::AacLc, 96, channels),
            &folder.path().join(format!("{kbits}-{channels}-lc.m4b")),
        );
        assert!(alike(&listen(&honest), &listen(&new)) > 0.97, "{kbits} {channels}");
    }
}
#[test]
fn details_chapters_and_cover_can_change_without_touching_the_sound() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    make(&original, &Recipe::default()).unwrap();
    let book = Book::open(&original).unwrap();
    let cancel = AtomicBool::new(false);

    let details = Details {
        title: "Neu".into(),
        narrator: String::new(),
        series: "Bücher".into(),
        part: "2".into(),
        ..book.details.clone()
    };
    let many: Vec<Chapter> =
        (0..400).map(|i| Chapter { start_ms: i * 25, title: format!("{} {i}", "ä".repeat(200)) }).collect();
    for (chapters, removed) in [(many, false), (Vec::new(), true)] {
        let cover = removed.then_some(None);
        let changes =
            Changes { details: Some(details.clone()), cover, chapters: Some(chapters.clone()), sound: None };
        let finished = save(&book, &changes, folder.path(), "test", &control(&cancel)).unwrap();
        let target = folder.path().join(format!("changed {removed}.m4b"));
        finished.name(&target, false).unwrap();
        let new = Book::open(&target).unwrap();
        assert_eq!((&new.details, &new.chapters), (&details, &chapters));
        assert_eq!(new.cover().is_none(), removed);
        assert_eq!(listen(&new), listen(&book));
        assert_eq!(new.kbits(), book.kbits());
    }
    // nothing is left behind, and a name that is taken stays taken
    let changes = Changes::default();
    let finished = save(&book, &changes, folder.path(), "test", &control(&cancel)).unwrap();
    assert!(finished.name(&original, false).is_err());
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 3);
}

#[test]
fn the_comparison_shows_the_same_moment() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    make(&original, &Recipe { seconds: 100.0, ..Recipe::default() }).unwrap();
    let book = Book::open(&original).unwrap();
    let cancel = AtomicBool::new(false);
    let source = book.source().unwrap();
    for (format, kbits, channels) in
        [(Format::AacLc, 96, 2), (Format::HeAac, 48, 1), (Format::HeAac, 32, 2), (Format::XheAac, 48, 1)]
    {
        let plan = settings(format, kbits, channels).plan(source.sound).unwrap();
        let levels = measure(source, channels, &control(&cancel)).unwrap();
        let conversion = Conversion::new(source, plan, Some(&levels)).unwrap();
        // the beginning, somewhere in the middle, and beyond the end
        for start in [0, 61_234, 99_000] {
            let before = preview::original(source, start, 4000).unwrap();
            let after = preview::converted(source, &conversion, start, 4000, &control(&cancel)).unwrap();
            let [before, after] = [before, after].map(|p| p.for_playing(48_000).unwrap());
            assert_eq!((before.frames(), after.frames()), (192_000, 192_000));
            let left = |p: &preview::Passage| p.samples.iter().step_by(2).copied().collect::<Vec<_>>();
            let alike = alike(&left(&before), &left(&after));
            assert!(alike > 0.9, "{format:?} {kbits} from {start}: {alike}");
        }
    }
}

#[cfg(unix)]
#[test]
fn the_new_book_has_the_rights_of_the_original() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("book.m4b");
    make(&original, &Recipe { seconds: 3.0, ..Recipe::default() }).unwrap();
    // Works only for root (in a container); everybody else tests with their own group.
    let _ = chown(&original, None, Some(12345));
    for (before, after) in [(0o644, 0o644), (0o640, 0o640), (0o664, 0o664), (0o444, 0o644), (0o600, 0o600)] {
        std::fs::set_permissions(&original, std::fs::Permissions::from_mode(before)).unwrap();
        let book = Book::open(&original).unwrap();
        let target = folder.path().join(format!("{before:o}.m4b"));
        let cancel = AtomicBool::new(false);
        let changes = Changes {
            details: Some(Details { title: "Neu".into(), ..book.details.clone() }),
            ..Changes::default()
        };
        save(&book, &changes, folder.path(), "test", &control(&cancel))
            .unwrap()
            .name(&target, false)
            .unwrap();
        let (new, old) = (target.metadata().unwrap(), original.metadata().unwrap());
        assert_eq!((new.permissions().mode() & 0o777, new.gid()), (after, old.gid()), "{before:o}");
    }
}
