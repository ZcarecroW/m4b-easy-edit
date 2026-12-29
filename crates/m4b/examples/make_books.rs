//! Makes audiobooks for trying things out:
//!
//! - `make_books <folder> [minutes]`: three books like real ones and a damaged file, for the E2E tests and pictures of
//!   the app. The first one lasts `minutes` (60). `<title>.png` in the folder becomes the cover of a book.
//! - `make_books <folder> xhe-1 | xhe-2`: the same words in every bitrate of xHE-AAC, for listening and comparing

use std::path::Path;
use std::sync::atomic::AtomicBool;

use m4b::chapters::Chapter;
use m4b::convert::{Conversion, measure};
use m4b::save::{Changes, save};
use m4b::settings::{Settings, bitrates};
use m4b::sound::Format;
use m4b::tags::Details;
use m4b::testing::{Recipe, control, make};
use m4b::{Book, Cover};

const TIME_MACHINE: [&str; 17] = [
    "Introduction",
    "The Machine",
    "The Time Traveller Returns",
    "Time Travelling",
    "In the Golden Age",
    "The Sunset of Mankind",
    "A Sudden Shock",
    "Explanation",
    "The Morlocks",
    "When Night Came",
    "The Palace of Green Porcelain",
    "In the Darkness",
    "The Trap of the White Sphinx",
    "The Further Vision",
    "The Time Traveller’s Return",
    "After the Story",
    "Epilogue",
];
const ALICE: [&str; 12] = [
    "Down the Rabbit-Hole",
    "The Pool of Tears",
    "A Caucus-Race and a Long Tale",
    "The Rabbit Sends in a Little Bill",
    "Advice from a Caterpillar",
    "Pig and Pepper",
    "A Mad Tea-Party",
    "The Queen’s Croquet-Ground",
    "The Mock Turtle’s Story",
    "The Lobster Quadrille",
    "Who Stole the Tarts?",
    "Alice’s Evidence",
];
const VERWANDLUNG: [&str; 3] = ["Erster Teil", "Zweiter Teil", "Dritter Teil"];

fn main() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let folder = Path::new(arguments.first().expect("a folder"));
    std::fs::create_dir_all(folder).unwrap();
    match arguments.get(1).map(String::as_str) {
        Some("xhe-1") => every_bitrate(folder, 1),
        Some("xhe-2") => every_bitrate(folder, 2),
        minutes => books(folder, minutes.map_or(60, |m| m.parse().expect("minutes"))),
    }
}

fn books(folder: &Path, minutes: u32) {
    let details = |title: &str, author: &str, year: &str, description: &str| Details {
        title: title.into(),
        author: author.into(),
        narrator: "A. Reader".into(),
        year: year.into(),
        genre: "Audiobook".into(),
        description: description.into(),
        ..Details::default()
    };
    let time_machine = details(
        "The Time Machine",
        "H. G. Wells",
        "1895",
        "An inventor builds a machine and travels to the year 802,701. There he meets two peoples: the gentle Eloi in \
         the light, and the Morlocks below the ground.",
    );
    let alice = details(
        "Alice’s Adventures in Wonderland",
        "Lewis Carroll",
        "1865",
        "A girl follows a white rabbit and falls into a world where nothing is as it should be.",
    );
    let verwandlung = details(
        "Die Verwandlung",
        "Franz Kafka",
        "1915",
        "Gregor Samsa erwacht eines Morgens und findet sich in ein Ungeziefer verwandelt.",
    );
    book(folder, "The Time Machine", minutes * 60, (44_100, 2, 128), &TIME_MACHINE, time_machine);
    book(folder, "Alice’s Adventures in Wonderland", 1500, (44_100, 1, 64), &ALICE, alice);
    book(folder, "Die Verwandlung", 180, (22_050, 1, 48), &VERWANDLUNG, verwandlung);

    // a download that was interrupted
    let whole = std::fs::read(folder.join("Die Verwandlung.m4b")).unwrap();
    std::fs::write(folder.join("Damaged book.m4b"), &whole[..whole.len() * 6 / 10]).unwrap();
}

fn book(
    folder: &Path,
    name: &str,
    seconds: u32,
    sound: (u32, u16, u32),
    chapters: &[&str],
    details: Details,
) {
    // Chapters are not all of the same length.
    let weights: Vec<u32> = (0..chapters.len() as u32).map(|i| 5 + i * 7 % 6).collect();
    let all: u32 = weights.iter().sum();
    let mut before = 0;
    let chapters = chapters.iter().zip(&weights).map(|(title, weight)| {
        let start_ms = u64::from(before) * u64::from(seconds) * 1000 / u64::from(all);
        before += weight;
        Chapter { start_ms, title: (*title).into() }
    });
    let piece = seconds.min(60);
    let (sample_rate, channels, kbits) = sound;
    let recipe = Recipe {
        seconds: piece as f32,
        repeat: seconds / piece,
        sample_rate,
        channels,
        kbits,
        chapters: chapters.collect(),
        details,
        cover: true,
    };
    let path = folder.join(format!("{name}.m4b"));
    make(&path, &recipe).unwrap();

    let picture = folder.join(format!("{name}.png"));
    if let Ok(data) = std::fs::read(picture) {
        let cancel = AtomicBool::new(false);
        let changes = Changes { cover: Some(Some(Cover::from_picture(data).unwrap())), ..Changes::default() };
        let made = {
            let book = Book::open(&path).unwrap();
            save(&book, &changes, folder, "test", &control(&cancel)).unwrap()
        };
        made.name(&path, true).unwrap();
    }
}

fn every_bitrate(folder: &Path, channels: u16) {
    let original = folder.join("book.m4b");
    make(&original, &Recipe::default()).unwrap();
    let book = Book::open(&original).unwrap();
    let cancel = AtomicBool::new(false);
    let source = book.source().unwrap();
    let levels = measure(source, channels, &control(&cancel)).unwrap();
    for kbits in bitrates(Format::XheAac, 44_100, channels) {
        let settings = Settings {
            format: Format::XheAac,
            kbits,
            channels: Some(channels),
            sample_rate: None,
            loudness: None,
        };
        let plan = settings.plan(source.sound).unwrap();
        let sound = Some(Conversion::new(source, plan, Some(&levels)).unwrap());
        let changes = Changes { sound, ..Changes::default() };
        let finished = save(&book, &changes, folder, "test", &control(&cancel)).unwrap();
        finished.name(&folder.join(format!("xhe-{kbits}.m4b")), true).unwrap();
    }
}
