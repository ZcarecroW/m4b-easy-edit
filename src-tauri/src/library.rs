//! The books that are open, and how the interface sees them.
//!
//! They live here and not in the interface: that one is unloaded while nobody looks at it.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use m4b::book::Unusable;
use m4b::level::Levels;
use m4b::settings::{Plan, Settings, bitrates, sample_rates, steps};
use m4b::sound::{Format, Sound};
use m4b::{Book, Chapter, Cover, Details};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SoundFormat.ts")]
pub enum SoundFormat {
    AacLc,
    HeAac,
    HeAacV2,
    XheAac,
    Alac,
    Flac,
    Mp3,
}

macro_rules! same_formats {
    ($($name:ident),*) => {
        impl From<Format> for SoundFormat {
            fn from(f: Format) -> Self { match f { $(Format::$name => Self::$name),* } }
        }
        impl From<SoundFormat> for Format {
            fn from(f: SoundFormat) -> Self { match f { $(SoundFormat::$name => Self::$name),* } }
        }
    };
}
same_formats!(AacLc, HeAac, HeAacV2, XheAac, Alac, Flac, Mp3);

/// The sound of an opened book.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SoundInfo.ts")]
pub struct SoundInfo {
    pub format: SoundFormat,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Why the sound cannot be converted.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind", content = "name")]
#[ts(export, export_to = "SoundProblem.ts")]
pub enum SoundProblem {
    Unknown(String),
    Protected(String),
    Damaged(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "BookDetails.ts")]
pub struct BookDetails {
    pub title: String,
    pub author: String,
    pub narrator: String,
    pub series: String,
    pub part: String,
    pub year: String,
    pub genre: String,
    pub publisher: String,
    pub description: String,
}

macro_rules! same_details {
    ($($field:ident),*) => {
        impl From<Details> for BookDetails {
            fn from(d: Details) -> Self { Self { $($field: d.$field),* } }
        }
        impl From<BookDetails> for Details {
            fn from(d: BookDetails) -> Self { Self { $($field: d.$field),* } }
        }
    };
}
same_details!(title, author, narrator, series, part, year, genre, publisher, description);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "BookChapter.ts")]
pub struct BookChapter {
    pub start_ms: u32,
    pub title: String,
}

impl From<BookChapter> for Chapter {
    fn from(c: BookChapter) -> Self {
        Self { start_ms: u64::from(c.start_ms), title: c.title }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "BookInfo.ts")]
pub struct BookInfo {
    pub id: u32,
    pub path: String,
    pub file_name: String,
    /// Bytes (more than 32 bits, exact up to 2^53).
    pub file_size: f64,
    pub duration_ms: u32,
    /// Average bitrate of the sound in kbit/s.
    pub kbits: u32,
    pub sound: Option<SoundInfo>,
    pub problem: Option<SoundProblem>,
    pub details: BookDetails,
    pub chapters: Vec<BookChapter>,
    /// Changes whenever the picture does (part of its address), `null` without one.
    pub cover: Option<u32>,
}

/// The sound a book is to get.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SoundSettings.ts")]
pub struct SoundSettings {
    pub format: SoundFormat,
    /// 0 (small) to 3 (best); `null` = exactly `kbits`
    pub level: Option<u8>,
    pub kbits: u32,
    /// 1 or 2, `null` = like the original
    pub channels: Option<u16>,
    /// `null` = what suits the bitrate
    pub sample_rate: Option<u32>,
    /// Wanted loudness in LUFS, `null` = leave the volume alone
    pub loudness: Option<f32>,
}

impl SoundSettings {
    /// For a certain recording: a level means other bitrates in mono than in stereo. Settings are also the suggestion for the
    /// next book and are given to all of them at once. What a book cannot have is replaced by what comes closest.
    pub fn plan(&self, sound: &Sound) -> AppResult<Plan> {
        let format = Format::from(self.format);
        let channels = self.channels.unwrap_or(sound.channels).clamp(1, 2);
        let wanted =
            self.level.map_or(self.kbits, |level| steps(format, channels)[usize::from(level.min(3))]);
        let kbits = possible(format, sound.sample_rate, channels, wanted);
        let settings =
            Settings { format, kbits, channels: Some(channels), sample_rate: None, loudness: self.loudness };
        let plan = settings.plan(sound)?;
        match self.sample_rate {
            Some(rate) if sample_rates(plan.format, sound.sample_rate, channels, kbits).contains(&rate) => {
                Ok(Plan { sample_rate: rate, ..plan })
            }
            _ => Ok(plan),
        }
    }
}

/// The largest bitrate that is not above the wanted one, or the smallest there is.
fn possible(format: Format, sample_rate: u32, channels: u16, wanted: u32) -> u32 {
    let offered = bitrates(format, sample_rate, channels);
    let fitting = offered.iter().rev().find(|kbits| **kbits <= wanted);
    fitting.or(offered.first()).copied().unwrap_or(wanted)
}

/// What certain settings mean for a certain book, and what else could be chosen.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Outlook.ts")]
pub struct Outlook {
    pub format: SoundFormat,
    pub kbits: u32,
    pub channels: u16,
    pub sample_rate: u32,
    /// Estimated size of the new file in bytes.
    pub bytes: f64,
    /// Four bitrates from "small" to "best".
    pub steps: [u32; 4],
    pub bitrates: Vec<u32>,
    pub sample_rates: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "LoudnessInfo.ts")]
pub struct LoudnessInfo {
    /// As people hear it, in LUFS.
    pub loudness: f32,
    /// What it takes to reach the usual loudness, in dB.
    pub gain: f32,
}

pub struct OpenBook {
    pub id: u32,
    pub book: Book,
    pub cover: Option<(u32, Cover)>,
    levels: Mutex<HashMap<u16, Arc<Levels>>>,
}

impl OpenBook {
    /// Measured once per number of channels.
    pub fn levels(&self, channels: u16) -> Option<Arc<Levels>> {
        lock(&self.levels).get(&channels).cloned()
    }

    pub fn keep_levels(&self, levels: Levels) -> Arc<Levels> {
        let levels = Arc::new(levels);
        lock(&self.levels).insert(levels.channels, levels.clone());
        levels
    }

    pub fn info(&self) -> BookInfo {
        let book = &self.book;
        BookInfo {
            id: self.id,
            path: shown(&book.path),
            file_name: book.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            file_size: book.file_size as f64,
            duration_ms: milliseconds(book.duration_ms),
            kbits: book.kbits(),
            sound: book.sound.as_ref().ok().map(|s| SoundInfo {
                format: s.format.into(),
                sample_rate: s.sample_rate,
                channels: s.channels,
            }),
            problem: book.sound.as_ref().err().map(|e| match e.clone() {
                Unusable::Unknown(name) => SoundProblem::Unknown(name),
                Unusable::Protected(name) => SoundProblem::Protected(name),
                Unusable::Damaged(what) => SoundProblem::Damaged(what),
            }),
            details: book.details.clone().into(),
            chapters: book
                .chapters
                .iter()
                .map(|c| BookChapter { start_ms: milliseconds(c.start_ms), title: c.title.clone() })
                .collect(),
            cover: self.cover.as_ref().map(|c| c.0),
        }
    }

    pub fn outlook(&self, settings: SoundSettings) -> AppResult<Outlook> {
        let source = self.book.source()?;
        let plan = settings.plan(source.sound)?;
        let original = source.sound.sample_rate;
        // everything that is not sound stays: picture, chapters, details
        let rest = self.book.file_size.saturating_sub(self.book.sound_bytes());
        Ok(Outlook {
            format: plan.format.into(),
            kbits: plan.kbits,
            channels: plan.channels,
            sample_rate: plan.sample_rate,
            bytes: (plan.bytes(source.sound.seconds()) + rest.min(20 << 20)) as f64,
            steps: steps(plan.format, plan.channels)
                .map(|k| possible(plan.format, original, plan.channels, k)),
            bitrates: bitrates(plan.format, original, plan.channels),
            sample_rates: sample_rates(plan.format, original, plan.channels, plan.kbits),
        })
    }
}

/// 49 days: enough for any book.
fn milliseconds(ms: u64) -> u32 {
    u32::try_from(ms).unwrap_or(u32::MAX)
}

/// Without Windows' `\\?\` in front.
pub fn shown(path: &Path) -> String {
    let path = path.to_string_lossy();
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned(),
    }
}

/// A lock nobody can poison for good: a panic in one job must not end all others.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct Library {
    books: Mutex<BTreeMap<u32, Arc<OpenBook>>>,
    /// Pictures that were chosen but not saved yet.
    pictures: Mutex<HashMap<u32, Cover>>,
    /// Files the program was started with.
    waiting: Mutex<Vec<PathBuf>>,
    numbers: AtomicU32,
}

impl Library {
    fn number(&self) -> u32 {
        self.numbers.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Opens the file, or reads it anew if it is open already.
    pub fn open(&self, path: &Path) -> AppResult<Arc<OpenBook>> {
        let path = std::path::absolute(path)?;
        let known = lock(&self.books).values().find(|b| b.book.path == path).map(|b| b.id);
        self.read(known.unwrap_or_else(|| self.number()), &path)
    }

    /// Reads a file under this number.
    pub fn read(&self, id: u32, path: &Path) -> AppResult<Arc<OpenBook>> {
        let book = Book::open(path)?;
        let cover = book.cover().map(|cover| (self.number(), cover));
        let entry = Arc::new(OpenBook { id, book, cover, levels: Mutex::default() });
        lock(&self.books).insert(id, entry.clone());
        Ok(entry)
    }

    pub fn close(&self, id: u32) {
        lock(&self.books).remove(&id);
    }

    pub fn get(&self, id: u32) -> AppResult<Arc<OpenBook>> {
        let entry = lock(&self.books).get(&id).cloned();
        entry.ok_or_else(|| AppError::InvalidInput(format!("book {id} is not open")))
    }

    pub fn all(&self) -> Vec<Arc<OpenBook>> {
        lock(&self.books).values().cloned().collect()
    }

    /// Keeps a chosen picture and returns its number.
    pub fn keep_picture(&self, cover: Cover) -> u32 {
        let number = self.number();
        lock(&self.pictures).insert(number, cover);
        number
    }

    /// A picture by its number: a chosen one or that of a book.
    pub fn picture(&self, number: u32) -> Option<Cover> {
        if let Some(cover) = lock(&self.pictures).get(&number) {
            return Some(cover.clone());
        }
        lock(&self.books)
            .values()
            .find_map(|b| b.cover.as_ref().filter(|c| c.0 == number).map(|c| c.1.clone()))
    }

    pub fn drop_picture(&self, number: u32) {
        lock(&self.pictures).remove(&number);
    }

    pub fn wait_for_interface(&self, paths: Vec<PathBuf>) {
        lock(&self.waiting).extend(paths);
    }

    pub fn take_waiting(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *lock(&self.waiting))
    }
}

const EXTENSIONS: [&str; 4] = ["m4b", "m4a", "mp4", "aax"];
/// Nobody drops more books at once; a whole drive by accident is possible.
const MOST_FILES: usize = 1000;

fn is_audiobook(path: &Path) -> bool {
    path.extension().is_some_and(|x| EXTENSIONS.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// The files among `paths`, and the audiobooks in the folders among them.
pub fn files_in(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn look(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        paths.sort();
        for path in paths {
            if found.len() >= MOST_FILES {
                return;
            }
            let Ok(kind) = path.symlink_metadata().map(|m| m.file_type()) else { continue };
            // no links: they can lead in circles
            if kind.is_dir() && depth < 8 {
                look(&path, depth + 1, found);
            } else if kind.is_file() && is_audiobook(&path) {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    for path in paths {
        if path.is_dir() {
            look(path, 0, &mut found);
        } else {
            found.push(path.clone());
        }
    }
    found.truncate(MOST_FILES);
    found
}

/// Audiobooks in a command line ("Open with", files dropped on the program).
pub fn files_in_arguments<A: AsRef<OsStr>>(arguments: &[A], folder: &Path) -> Vec<PathBuf> {
    let arguments = arguments.iter().skip(1).map(AsRef::as_ref);
    let paths = arguments.filter(|a| !a.as_encoded_bytes().starts_with(b"--")).map(|a| folder.join(a));
    paths.filter(|p| p.is_dir() || (p.is_file() && is_audiobook(p))).collect()
}

#[cfg(test)]
mod tests {
    use m4b::testing::{Recipe, make};

    use super::*;

    #[test]
    fn opening_twice_is_one_book() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.m4b");
        make(&path, &Recipe { seconds: 2.0, ..Recipe::default() }).unwrap();
        let library = Library::default();
        let first = library.open(&path).unwrap();
        let second = library.open(&path).unwrap();
        assert_eq!((first.id, library.all().len()), (second.id, 1));
        let info = second.info();
        assert_eq!(
            (info.file_name.as_str(), info.details.title.as_str()),
            ("a.m4b", "Der Ärger mit den Büchern")
        );
        assert_eq!(library.picture(info.cover.unwrap()), second.book.cover());
        library.close(first.id);
        assert!(library.get(first.id).is_err());
        assert!(library.open(&folder.path().join("missing.m4b")).is_err());
    }

    #[test]
    fn folders_are_searched() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("series/two")).unwrap();
        for name in ["b.M4B", "a.m4b", "notes.txt", "series/two/c.m4a"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        let found = files_in(&[folder.path().to_owned()]);
        let names: Vec<_> =
            found.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.m4b", "b.M4B", "c.m4a"]);
        let arguments = ["app.exe", "--autostart", "a.m4b", "notes.txt", "missing.m4b"].map(String::from);
        assert_eq!(files_in_arguments(&arguments, folder.path()), [folder.path().join("a.m4b")]);
        // Linux: names are bytes, not always text
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::ffi::OsStrExt;
            let odd = OsStr::from_bytes(b"B\xfccher.m4b");
            std::fs::write(folder.path().join(odd), "").unwrap();
            assert_eq!(
                files_in_arguments(&[OsStr::new("app"), odd], folder.path()),
                [folder.path().join(odd)]
            );
        }
    }

    #[test]
    fn paths_for_people() {
        assert_eq!(shown(Path::new(r"\\?\C:\Books\a.m4b")), r"C:\Books\a.m4b");
        assert_eq!(shown(Path::new(r"\\?\UNC\nas\books\a.m4b")), r"\\nas\books\a.m4b");
        assert_eq!(shown(Path::new("/home/a.m4b")), "/home/a.m4b");
    }

    #[test]
    fn an_outlook_for_a_book() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.m4b");
        make(&path, &Recipe { seconds: 10.0, ..Recipe::default() }).unwrap();
        let book = Library::default().open(&path).unwrap();
        let mut settings = SoundSettings {
            format: SoundFormat::HeAac,
            level: None,
            kbits: 48,
            channels: None,
            sample_rate: None,
            loudness: None,
        };
        let outlook = book.outlook(settings).unwrap();
        assert_eq!((outlook.format, outlook.channels, outlook.sample_rate), (SoundFormat::HeAac, 2, 44_100));
        assert!((60_000.0..80_000.0).contains(&outlook.bytes), "{}", outlook.bytes);
        assert_eq!(outlook.steps, [32, 48, 64, 96]);
        settings.kbits = 32;
        assert_eq!(book.outlook(settings).unwrap().format, SoundFormat::HeAacV2);
        // the same step means less for one channel
        settings = SoundSettings { level: Some(1), ..settings };
        assert_eq!(book.outlook(settings).unwrap().kbits, 48);
        assert_eq!(book.outlook(SoundSettings { channels: Some(1), ..settings }).unwrap().kbits, 32);
        // What the book cannot have becomes what comes closest: these may be the settings of another book.
        settings.level = None;
        for (kbits, channels, sample_rate, becomes) in [
            (7, 2, None, (16, 44_100)),
            (128, 1, None, (64, 44_100)),
            (100, 2, Some(48_000), (96, 44_100)),
            (64, 2, Some(32_000), (64, 32_000)),
        ] {
            let outlook = book
                .outlook(SoundSettings { kbits, channels: Some(channels), sample_rate, ..settings })
                .unwrap();
            assert_eq!((outlook.kbits, outlook.sample_rate), becomes);
        }
    }

    #[test]
    fn every_level_works_with_every_recording() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.m4b");
        make(&path, &Recipe { seconds: 2.0, ..Recipe::default() }).unwrap();
        let some = Book::open(&path).unwrap().sound.unwrap();
        for sample_rate in [8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000] {
            for channels in [1, 2] {
                let mut sound = some.clone();
                (sound.sample_rate, sound.channels) = (sample_rate, channels);
                for format in [SoundFormat::AacLc, SoundFormat::HeAac, SoundFormat::XheAac] {
                    for level in 0..4 {
                        let settings = SoundSettings {
                            format,
                            level: Some(level),
                            kbits: 48,
                            channels: None,
                            sample_rate: None,
                            loudness: None,
                        };
                        assert!(settings.plan(&sound).is_ok(), "{sample_rate} {channels} {settings:?}");
                    }
                }
            }
        }
    }
}
