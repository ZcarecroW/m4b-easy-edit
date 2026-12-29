//! Files from strangers. Whatever is wrong with one, the answer is a book or an error: no crash, no endless work, and no
//! gigabytes of memory because a number in the file says so.
//!
//! `M4B_DAMAGED=100000 cargo test --release -p m4b --test damaged` looks longer, `M4B_DAMAGED=4057..4058` at one of them and says
//! where it crashes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use m4b::save::{Changes, save};
use m4b::testing::{Recipe, control, make};
use m4b::{Book, Chapter, Details};

/// Counts how much memory is in use.
struct Counting;
static USED: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

fn grown(by: usize) {
    MOST.fetch_max(USED.fetch_add(by, Relaxed) + by, Relaxed);
}

// SAFETY: everything is passed on to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grown(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grown(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, data: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(data, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize % sides.max(1)
    }
}

/// Where the index and the sound are in a file made by the app.
fn boxes(file: &[u8]) -> (Range<usize>, Range<usize>) {
    let (mut moov, mut mdat, mut at) = (0..0, 0..0, 0);
    while at + 8 <= file.len() {
        let size = match u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) {
            1 => u64::from_be_bytes(file[at + 8..at + 16].try_into().unwrap()) as usize,
            size => size as usize,
        };
        match &file[at + 4..at + 8] {
            b"moov" => moov = at..at + size,
            b"mdat" => mdat = at + 16..at + size,
            _ => {}
        }
        at += size.max(8);
    }
    (moov, mdat)
}

const NUMBERS: [u32; 9] = [0, 1, 2, 7, 0xffff, 0x7fff_ffff, 0x8000_0000, 0xffff_fff0, 0xffff_ffff];

fn damage(file: &mut Vec<u8>, moov: &Range<usize>, mdat: &Range<usize>, dice: &mut Dice) {
    for _ in 0..=dice.roll(3) {
        let at = moov.start + dice.roll(moov.len() - 16);
        match dice.roll(8) {
            0..=2 => file[at] ^= 1 << dice.roll(8),
            3..=5 => file[at..at + 4].copy_from_slice(&NUMBERS[dice.roll(NUMBERS.len())].to_be_bytes()),
            6 => {
                let other = moov.start + dice.roll(moov.len() - 64);
                file.copy_within(other..other + 32, at.min(moov.end - 32));
            }
            _ => {
                for _ in 0..200 {
                    let at = mdat.start + dice.roll(mdat.len());
                    file[at] = dice.roll(256) as u8;
                }
            }
        }
    }
    if dice.roll(12) == 0 {
        file.truncate(dice.roll(file.len()));
    }
}

/// Everything the app does with a book that somebody opens.
fn use_it(path: &Path, folder: &Path, write: bool) -> bool {
    let Ok(book) = Book::open(path) else { return false };
    let _ = (book.cover(), book.kbits(), book.sound_bytes());
    if let Ok(source) = book.source() {
        let (rate, length) = (source.sound.sample_rate as usize, source.sound.length);
        if let Ok(mut reader) = source.reader() {
            for start in [0, length / 2, length.saturating_sub(500)] {
                let _ = reader.read(start, rate.min(48_000) / 4);
            }
        }
    }
    if write {
        let changes = Changes {
            details: Some(Details { title: "Neu".into(), ..book.details.clone() }),
            chapters: Some(vec![Chapter { start_ms: 0, title: "Eins".into() }]),
            ..Changes::default()
        };
        // Dropped without a name: the unfinished file goes away.
        let _ = save(&book, &changes, folder, "test", &control(&AtomicBool::new(false)));
    }
    true
}

#[test]
fn damaged_files_neither_crash_nor_eat_memory() {
    let folder = tempfile::tempdir().unwrap();
    let whole = folder.path().join("whole.m4b");
    make(&whole, &Recipe { seconds: 6.0, channels: 1, kbits: 64, ..Recipe::default() }).unwrap();
    let whole = std::fs::read(whole).unwrap();
    let (moov, mdat) = boxes(&whole);
    assert!(!moov.is_empty() && !mdat.is_empty());

    let wanted = std::env::var("M4B_DAMAGED").unwrap_or_else(|_| "1500".into());
    let number = |text: &str| text.parse::<u64>().expect("a number");
    let rounds = match wanted.split_once("..") {
        Some((from, to)) => number(from)..number(to),
        None => 0..number(&wanted),
    };
    let path = folder.path().join("damaged.m4b");
    if !wanted.contains("..") {
        std::panic::set_hook(Box::new(|_| {}));
    }
    let (mut opened, mut slowest, mut hungriest) = (0, (Duration::ZERO, 0), (0, 0));
    let mut crashed = Vec::new();
    for round in rounds {
        let mut file = whole.clone();
        damage(&mut file, &moov, &mdat, &mut Dice(round.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1));
        std::fs::write(&path, &file).unwrap();
        MOST.store(USED.load(Relaxed), Relaxed);
        let (before, start) = (USED.load(Relaxed), Instant::now());
        match catch_unwind(AssertUnwindSafe(|| use_it(&path, folder.path(), round % 6 == 0))) {
            Ok(book) => opened += u32::from(book),
            Err(_) => crashed.push(round),
        }
        slowest = slowest.max((start.elapsed(), round));
        hungriest = hungriest.max((MOST.load(Relaxed).saturating_sub(before), round));
    }
    let _ = std::panic::take_hook();
    println!(
        "{wanted} damaged files, {opened} could be opened anyway; slowest {slowest:?}, most memory {hungriest:?}"
    );
    assert_eq!(crashed, [0u64; 0], "these rounds crashed");
    assert!(slowest.0 < Duration::from_secs(5), "{slowest:?}");
    assert!(hungriest.0 < 64 << 20, "{hungriest:?}");
}
