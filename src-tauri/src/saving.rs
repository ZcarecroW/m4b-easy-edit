//! Saving a book: convert, write, check, and put the new file in its place.
//!
//! What has been calculated for minutes is never thrown away because of the last step: if the original cannot be replaced
//! (another program holds it), the new book lies beside it. And no original is ever deleted: it goes to the recycle bin.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use m4b::convert::{Conversion, measure};
use m4b::level::Levels;
use m4b::save::{Changes, Finished, UNFINISHED};
use m4b::sound::Format;
use m4b::work::Control;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{AppError, AppErrorKind, AppResult};
use crate::library::{BookChapter, BookDetails, BookInfo, Library, OpenBook, SoundSettings, lock, shown};

/// Noted in every converted file as the encoder.
const PROGRAM: &str = concat!("M4B Easy Edit ", env!("CARGO_PKG_VERSION"), " (Fraunhofer FDK AAC 3.0.0)");

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind", content = "picture")]
#[ts(export, export_to = "CoverChange.ts")]
pub enum CoverChange {
    Keep,
    Remove,
    New(u32),
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export, export_to = "SaveTarget.ts")]
pub enum SaveTarget {
    /// A new file next to the original, with this word behind its name.
    Beside {
        suffix: String,
    },
    /// The original goes to the recycle bin.
    Replace,
    File {
        path: String,
    },
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SaveRequest.ts")]
pub struct SaveRequest {
    pub book: u32,
    /// `null` = as it is, here and below
    pub details: Option<BookDetails>,
    pub cover: CoverChange,
    pub chapters: Option<Vec<BookChapter>>,
    pub sound: Option<SoundSettings>,
    pub target: SaveTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SavePhase.ts")]
pub enum SavePhase {
    /// Measuring the loudness of the whole book.
    Measuring,
    Converting,
    /// Copying the sound as it is.
    Writing,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SaveProgress.ts")]
pub struct SaveProgress {
    pub phase: SavePhase,
    /// From 0 to 1, for this phase.
    pub progress: f32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Saved.ts")]
pub struct Saved {
    pub path: String,
    pub file_name: String,
    pub bytes: f64,
    /// Places of the original that could not be read and are silent now.
    pub damaged: u32,
    pub replaced: bool,
    /// The original was to be replaced, but that was not possible: the new book lies beside it.
    pub not_replaced: Option<AppErrorKind>,
    /// The chosen name was not possible, for this reason: the new book has another one.
    pub other_name: Option<AppErrorKind>,
    /// The original could not go to the recycle bin and is still there, under this name.
    pub original_kept: Option<String>,
    /// The new state of the opened book, if its file was replaced.
    pub book: Option<BookInfo>,
}

/// Where replaced originals go. Tests use a folder: the user's recycle bin is none of their business.
#[derive(Debug, Clone)]
pub enum Bin {
    System,
    Folder(PathBuf),
}

impl Bin {
    fn take(&self, path: &Path) -> Result<(), String> {
        match self {
            Self::System => trash::delete(path).map_err(|e| e.to_string()),
            Self::Folder(folder) => {
                std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
                let name = path.file_name().ok_or("no name")?;
                std::fs::rename(path, folder.join(name)).map_err(|e| e.to_string())
            }
        }
    }
}

/// Sends progress at most ten times a second.
pub struct Reporter<'a> {
    send: &'a (dyn Fn(SaveProgress) + Sync),
    last: Mutex<Option<Instant>>,
}

impl<'a> Reporter<'a> {
    pub fn new(send: &'a (dyn Fn(SaveProgress) + Sync)) -> Self {
        Self { send, last: Mutex::new(None) }
    }

    fn report(&self, phase: SavePhase, progress: f32) {
        let mut last = lock(&self.last);
        if progress > 0.0 && progress < 1.0 && last.is_some_and(|l| l.elapsed() < Duration::from_millis(100))
        {
            return;
        }
        *last = Some(Instant::now());
        (self.send)(SaveProgress { phase, progress });
    }
}

/// What a calculation may use of the computer.
pub struct Means<'a> {
    pub threads: usize,
    pub on_thread: &'a (dyn Fn() + Sync),
    pub cancel: &'a AtomicBool,
}

impl Means<'_> {
    fn control<'b>(&'b self, progress: &'b (dyn Fn(f32) + Sync)) -> Control<'b> {
        Control { threads: self.threads, on_thread: self.on_thread, progress, cancel: self.cancel }
    }
}

/// The loudness of a book for this number of channels, measured at most once.
pub fn levels(
    entry: &OpenBook,
    channels: u16,
    means: &Means,
    progress: &(dyn Fn(f32) + Sync),
) -> AppResult<Arc<Levels>> {
    if let Some(levels) = entry.levels(channels) {
        return Ok(levels);
    }
    progress(0.0);
    let levels = measure(entry.book.source()?, channels, &means.control(progress))?;
    Ok(entry.keep_levels(levels))
}

/// Does the whole work. `note` is told the folder before anything is written there.
pub fn save(
    library: &Library,
    request: SaveRequest,
    means: &Means,
    reporter: &Reporter,
    bin: &Bin,
    note: &dyn Fn(&Path),
) -> AppResult<Saved> {
    let entry = library.get(request.book)?;
    let book = &entry.book;
    let (target, replace) = match &request.target {
        SaveTarget::Replace => (book.path.clone(), true),
        SaveTarget::Beside { suffix } => (beside(&book.path, suffix), false),
        SaveTarget::File { path } => {
            let path = std::path::absolute(path)?;
            let same = same_file(&path, &book.path);
            (path, same)
        }
    };
    // A link stays a link: the file it leads to is the one that is replaced.
    let target = if replace && target.is_symlink() { target.canonicalize()? } else { target };
    let folder = target.parent().ok_or_else(|| AppError::InvalidInput("a file without a folder".into()))?;

    let plan = match request.sound {
        Some(settings) => Some(settings.plan(book.source()?.sound)?),
        None => None,
    };
    let measured = match plan {
        Some(plan) if plan.format == Format::XheAac || plan.loudness.is_some() => {
            let progress = |p| reporter.report(SavePhase::Measuring, p);
            Some(levels(&entry, plan.channels, means, &progress)?)
        }
        _ => None,
    };
    let sound = match plan {
        Some(plan) => Some(Conversion::new(book.source()?, plan, measured.as_deref())?),
        None => None,
    };
    let cover = match request.cover {
        CoverChange::Keep => None,
        CoverChange::Remove => Some(None),
        CoverChange::New(number) => {
            let picture = library.picture(number);
            Some(Some(picture.ok_or_else(|| AppError::InvalidInput(format!("picture {number} is gone")))?))
        }
    };
    let phase = if sound.is_some() { SavePhase::Converting } else { SavePhase::Writing };
    let changes = Changes {
        details: request.details.map(Into::into),
        cover,
        chapters: request.chapters.map(|c| c.into_iter().map(Into::into).collect()),
        sound,
    };
    note(folder);
    let progress = |p| reporter.report(phase, p);
    let finished = m4b::save::save(book, &changes, folder, PROGRAM, &means.control(&progress))?;

    let (bytes, damaged) = (finished.bytes, finished.damaged);
    let mut saved = Saved {
        path: String::new(),
        file_name: String::new(),
        bytes: bytes as f64,
        damaged,
        replaced: false,
        not_replaced: None,
        other_name: None,
        original_kept: None,
        book: None,
    };
    let place = if replace && damaged == 0 {
        match put_in_place(finished, &target, bin) {
            Ok(kept) => {
                saved.replaced = true;
                saved.original_kept = kept.map(|p| shown(&p));
                target
            }
            Err((finished, reason)) => {
                log::warn!("the original was not replaced: {reason}");
                saved.not_replaced = Some(reason.kind());
                name_beside(finished, &target)?
            }
        }
    } else if replace {
        // Holes in the new book: the user has to decide, with both of them at hand.
        saved.not_replaced = Some(AppErrorKind::Damaged);
        name_beside(finished, &target)?
    } else {
        // For a chosen file the dialog has asked whether to replace an old one.
        let (overwrite, again) = match &request.target {
            SaveTarget::Beside { suffix } => (false, beside(&book.path, suffix)),
            _ => (true, beside(&target, "M4B Easy Edit")),
        };
        match finished.try_name(&target, overwrite) {
            Ok(()) => target,
            // Somebody else has taken the name or holds that file. An hour of work deserves a second try.
            Err((finished, e)) => {
                log::warn!("{}: {e}", target.display());
                finished.name(&again, false)?;
                // only news to somebody who has chosen the name
                saved.other_name = overwrite.then(|| AppError::from(e).kind());
                again
            }
        }
    };
    if saved.replaced {
        // still opened by the name the user knows
        let opened = if book.path.is_symlink() { &book.path } else { &place };
        saved.book = Some(library.read(request.book, opened)?.info());
        if let CoverChange::New(number) = request.cover {
            library.drop_picture(number);
        }
    }
    saved.file_name = place.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    saved.path = shown(&place);
    Ok(saved)
}

/// Also under another name: other capital letters, a link, a drive letter for a network folder. The system knows by the
/// number of the file; the names are compared in case a program lets nobody open it.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || same_file::is_same_file(a, b).unwrap_or(false)
        || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// The new file takes the name of the original. On failure everything is as before and the new file comes back.
fn put_in_place(
    finished: Finished,
    original: &Path,
    bin: &Bin,
) -> Result<Option<PathBuf>, (Finished, AppError)> {
    let aside = beside(original, "Original");
    if let Err(e) = std::fs::rename(original, &aside) {
        return Err((finished, e.into()));
    }
    if let Err((finished, e)) = finished.try_name(original, false) {
        let back = std::fs::rename(&aside, original);
        if let Err(e) = back {
            log::error!("the original is now called {}: {e}", aside.display());
        }
        return Err((finished, e.into()));
    }
    match bin.take(&aside) {
        Ok(()) => Ok(None),
        // network drives and memory cards have no recycle bin
        Err(e) => {
            log::warn!("no recycle bin for {}: {e}", aside.display());
            Ok(Some(aside))
        }
    }
}

fn name_beside(finished: Finished, original: &Path) -> AppResult<PathBuf> {
    let place = beside(original, "M4B Easy Edit");
    finished.name(&place, false)?;
    Ok(place)
}

/// A free name next to the file: "Book (HE-AAC 48).m4b", then "Book (HE-AAC 48) 2.m4b".
pub fn beside(path: &Path, suffix: &str) -> PathBuf {
    const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = without_format(&stem);
    let suffix: String =
        suffix.chars().filter(|c| !c.is_control() && !FORBIDDEN.contains(c)).take(60).collect();
    let extension = path.extension().map_or("m4b".into(), |x| x.to_string_lossy().into_owned());
    let behind = if suffix.trim().is_empty() { String::new() } else { format!(" ({})", suffix.trim()) };
    let named = |number: String| {
        let end = format!("{behind}{number}.{extension}");
        path.with_file_name(format!("{}{end}", shortened(stem, LONGEST_NAME.saturating_sub(length(&end)))))
    };
    let first = named(String::new());
    let more = (2..).map(|n| named(format!(" {n}")));
    std::iter::once(first).chain(more).find(|p| !p.exists()).expect("there is always a next number")
}

/// No file system takes longer names: Windows counts UTF-16 units, Linux bytes.
const LONGEST_NAME: usize = 255;

fn length(name: &str) -> usize {
    if cfg!(windows) { name.encode_utf16().count() } else { name.len() }
}

fn shortened(name: &str, longest: usize) -> &str {
    let mut name = name;
    while length(name) > longest {
        name = &name[..name.floor_char_boundary(name.len() - 1)];
    }
    name.trim_end()
}

/// "Book (HE-AAC 48)" -> "Book": converting again does not make the name longer and longer.
fn without_format(stem: &str) -> &str {
    let Some((name, format)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) else { return stem };
    let known = ["AAC-LC ", "HE-AAC ", "xHE-AAC "].iter().any(|f| {
        format
            .strip_prefix(f)
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    });
    if known && !name.is_empty() { name } else { stem }
}

/// Folders in which files are being written. If the program is ended by force, the next start cleans up there.
pub struct Unfinished(PathBuf);

impl Unfinished {
    pub fn new(list: PathBuf) -> Self {
        Self(list)
    }

    fn read(&self) -> Vec<PathBuf> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        text.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()
    }

    pub fn note(&self, folder: &Path) {
        let mut folders = self.read();
        if folders.iter().any(|f| f == folder) {
            return;
        }
        folders.push(folder.to_owned());
        let text: String = folders.iter().map(|f| format!("{}\n", f.display())).collect();
        let saved = self
            .0
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&self.0, text));
        if let Err(e) = saved {
            log::warn!("unfinished files could not be noted: {e}");
        }
    }

    /// Everything went well: nothing to clean up.
    pub fn done(&self) {
        let _ = std::fs::remove_file(&self.0);
    }

    /// Removes what an earlier run has left behind. Only files with the app's own name for them.
    pub fn clean_up(&self) {
        for folder in self.read() {
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let ours = name.starts_with(UNFINISHED) && name.ends_with(".part");
                if ours && entry.file_type().is_ok_and(|t| t.is_file()) {
                    match std::fs::remove_file(entry.path()) {
                        Ok(()) => log::info!("removed the unfinished file {}", entry.path().display()),
                        Err(e) => log::warn!("{}: {e}", entry.path().display()),
                    }
                }
            }
        }
        self.done();
    }
}

#[cfg(test)]
mod tests {
    use m4b::testing::{Recipe, make};

    use super::*;
    use crate::library::SoundFormat;

    struct Shelf {
        folder: tempfile::TempDir,
        library: Library,
        id: u32,
    }

    impl Shelf {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("Buch.m4b");
            make(&path, &Recipe { seconds: 6.0, ..Recipe::default() }).unwrap();
            let library = Library::default();
            let id = library.open(&path).unwrap().id;
            Self { folder, library, id }
        }

        fn save(&self, target: SaveTarget, sound: Option<SoundSettings>, bin: &Bin) -> AppResult<Saved> {
            let details = BookDetails { title: "Neu".into(), ..self.library.get(self.id)?.info().details };
            let request = SaveRequest {
                book: self.id,
                details: Some(details),
                cover: CoverChange::Keep,
                chapters: None,
                sound,
                target,
            };
            let cancel = AtomicBool::new(false);
            let means = Means { threads: 3, on_thread: &|| {}, cancel: &cancel };
            save(&self.library, request, &means, &Reporter::new(&|_| {}), bin, &|_| {})
        }

        fn names(&self) -> Vec<String> {
            let entries = std::fs::read_dir(self.folder.path()).unwrap();
            let mut names: Vec<String> =
                entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }

        fn bin(&self) -> Bin {
            Bin::Folder(self.folder.path().join("bin"))
        }
    }

    fn he_aac(kbits: u32) -> Option<SoundSettings> {
        let format = SoundFormat::HeAac;
        Some(SoundSettings {
            format,
            level: None,
            kbits,
            channels: Some(1),
            sample_rate: None,
            loudness: Some(-18.0),
        })
    }

    #[test]
    fn a_new_file_beside_the_original() {
        let shelf = Shelf::new();
        let suffix = || SaveTarget::Beside { suffix: "HE-AAC 48".into() };
        let saved = shelf.save(suffix(), he_aac(48), &shelf.bin()).unwrap();
        assert_eq!(
            (saved.file_name.as_str(), saved.replaced, saved.damaged),
            ("Buch (HE-AAC 48).m4b", false, 0)
        );
        shelf.save(suffix(), None, &shelf.bin()).unwrap();
        assert_eq!(shelf.names(), ["Buch (HE-AAC 48) 2.m4b", "Buch (HE-AAC 48).m4b", "Buch.m4b"]);
        // the opened book is still the original
        assert_eq!(shelf.library.get(shelf.id).unwrap().info().details.title, "Der Ärger mit den Büchern");
    }

    #[test]
    fn replacing_moves_the_original_to_the_bin() {
        let shelf = Shelf::new();
        let saved = shelf.save(SaveTarget::Replace, he_aac(32), &shelf.bin()).unwrap();
        assert!(saved.replaced && saved.not_replaced.is_none() && saved.original_kept.is_none());
        let book = saved.book.unwrap();
        assert_eq!((book.id, book.details.title.as_str()), (shelf.id, "Neu"));
        assert_eq!(book.sound.unwrap().format, SoundFormat::HeAac);
        assert_eq!(shelf.names(), ["Buch.m4b", "bin"]);
        assert!(shelf.folder.path().join("bin/Buch (Original).m4b").is_file());
        // and once more with the new file
        assert!(shelf.save(SaveTarget::Replace, None, &shelf.bin()).unwrap().replaced);
    }

    #[test]
    fn without_a_bin_the_original_stays_under_another_name() {
        let shelf = Shelf::new();
        // a file where the bin should be: moving into it fails
        std::fs::write(shelf.folder.path().join("no-bin"), "").unwrap();
        let bin = Bin::Folder(shelf.folder.path().join("no-bin"));
        let saved = shelf.save(SaveTarget::Replace, None, &bin).unwrap();
        assert!(saved.replaced);
        assert!(saved.original_kept.unwrap().ends_with("Buch (Original).m4b"));
        assert_eq!(shelf.names(), ["Buch (Original).m4b", "Buch.m4b", "no-bin"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_book_in_use_is_not_replaced_and_nothing_is_lost() {
        use std::os::windows::fs::OpenOptionsExt;
        let shelf = Shelf::new();
        // like a player: others may read, but not rename
        let path = shelf.folder.path().join("Buch.m4b");
        let player = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let saved = shelf.save(SaveTarget::Replace, he_aac(48), &shelf.bin()).unwrap();
        assert_eq!((saved.replaced, saved.not_replaced), (false, Some(AppErrorKind::InUse)));
        assert_eq!(shelf.names(), ["Buch (M4B Easy Edit).m4b", "Buch.m4b"]);
        drop(player);
    }

    #[test]
    fn choosing_the_original_itself_means_replacing() {
        let shelf = Shelf::new();
        let path = shelf.folder.path().join("Buch.m4b").to_string_lossy().into_owned();
        assert!(shelf.save(SaveTarget::File { path }, None, &shelf.bin()).unwrap().replaced);
        let other = shelf.folder.path().join("anders.m4b").to_string_lossy().into_owned();
        let saved = shelf.save(SaveTarget::File { path: other }, None, &shelf.bin()).unwrap();
        assert_eq!((saved.replaced, saved.file_name.as_str()), (false, "anders.m4b"));
    }

    #[test]
    fn the_original_under_another_spelling_is_still_the_original() {
        let shelf = Shelf::new();
        #[cfg(windows)]
        let alias = shelf.folder.path().join("BUCH.M4B");
        #[cfg(unix)]
        let alias = {
            let link = shelf.folder.path().join("link.m4b");
            std::os::unix::fs::symlink(shelf.folder.path().join("Buch.m4b"), &link).unwrap();
            link
        };
        let path = alias.to_string_lossy().into_owned();
        let saved = shelf.save(SaveTarget::File { path }, None, &shelf.bin()).unwrap();
        assert!(saved.replaced);
        assert!(shelf.folder.path().join("bin/Buch (Original).m4b").is_file());
    }

    /// The same file by two names, for the system: what a FAT stick on Linux or a second way to a network folder looks like.
    #[test]
    fn files_are_compared_by_what_they_are() {
        let shelf = Shelf::new();
        let (path, twin) = (shelf.folder.path().join("Buch.m4b"), shelf.folder.path().join("twin.m4b"));
        std::fs::hard_link(&path, &twin).unwrap();
        assert!(same_file(&path, &twin));
        std::fs::copy(&path, shelf.folder.path().join("copy.m4b")).unwrap();
        assert!(!same_file(&path, &shelf.folder.path().join("copy.m4b")));
        assert!(!same_file(&path, &shelf.folder.path().join("missing.m4b")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        let shelf = Shelf::new();
        let real = shelf.folder.path().join("Buch.m4b");
        let shown = shelf.folder.path().join("shown");
        std::fs::create_dir(&shown).unwrap();
        let link = shown.join("link.m4b");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let id = shelf.library.open(&link).unwrap().id;
        let linked = Shelf { id, ..shelf };
        for target in [SaveTarget::Replace, SaveTarget::File { path: real.to_string_lossy().into() }] {
            let saved = linked.save(target, None, &linked.bin()).unwrap();
            assert!(saved.replaced && link.is_symlink() && !real.is_symlink());
            assert_eq!(saved.book.unwrap().path, link.to_string_lossy());
            assert_eq!(m4b::Book::open(&real).unwrap().details.title, "Neu");
            assert_eq!(std::fs::read_dir(&shown).unwrap().count(), 1);
        }
    }

    #[test]
    fn long_names_are_shortened_and_nothing_is_lost() {
        let shelf = Shelf::new();
        // as long as a name may be: 125 letters of two bytes each
        let path = shelf.folder.path().join(format!("{}.m4b", "ж".repeat(125)));
        std::fs::rename(shelf.folder.path().join("Buch.m4b"), &path).unwrap();
        let id = shelf.library.open(&path).unwrap().id;
        let shelf = Shelf { id, ..shelf };
        for target in [SaveTarget::Beside { suffix: "HE-AAC 48".into() }, SaveTarget::Replace] {
            let saved = shelf.save(target, None, &shelf.bin()).unwrap();
            assert!(length(&saved.file_name) <= LONGEST_NAME, "{}", saved.file_name);
        }
        let long = shelf.folder.path().join(format!("{}.m4b", "x".repeat(251)));
        for n in ["", "neu"] {
            assert_eq!(length(&beside(&long, n).file_name().unwrap().to_string_lossy()), LONGEST_NAME);
        }
    }

    #[test]
    fn a_name_that_was_taken_meanwhile() {
        let shelf = Shelf::new();
        // a folder of that name: it cannot be overwritten
        let path = shelf.folder.path().join("neu.m4b");
        std::fs::create_dir(&path).unwrap();
        let target = SaveTarget::File { path: path.to_string_lossy().into() };
        let saved = shelf.save(target, None, &shelf.bin()).unwrap();
        assert_eq!((saved.file_name.as_str(), saved.replaced), ("neu (M4B Easy Edit).m4b", false));
        assert!(saved.other_name.is_some());
    }

    #[test]
    fn names() {
        let folder = tempfile::tempdir().unwrap();
        let name = |file: &str, suffix: &str| {
            let path = beside(&folder.path().join(file), suffix);
            path.file_name().unwrap().to_string_lossy().into_owned()
        };
        assert_eq!(name("Buch (HE-AAC 48).m4b", "xHE-AAC 24"), "Buch (xHE-AAC 24).m4b");
        assert_eq!(name("Buch (ungekürzt).m4b", "AAC-LC 64"), "Buch (ungekürzt) (AAC-LC 64).m4b");
        assert_eq!(name("Buch.m4b", "../..\\x:y"), "Buch (....xy).m4b");
        assert_eq!(name("Teil 1.5.m4b", "neu"), "Teil 1.5 (neu).m4b");
    }

    #[test]
    fn left_overs_are_removed_and_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let books = folder.path().join("books");
        std::fs::create_dir(&books).unwrap();
        for name in [".m4b-easy-edit-abc.part", "Buch.m4b", "x.part", ".m4b-easy-edit-abc.txt"] {
            std::fs::write(books.join(name), "").unwrap();
        }
        let list = Unfinished::new(folder.path().join("data/unfinished.txt"));
        list.note(&books);
        list.note(&books);
        list.clean_up();
        let mut left: Vec<_> = std::fs::read_dir(&books).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, [".m4b-easy-edit-abc.txt", "Buch.m4b", "x.part"]);
        assert!(!folder.path().join("data/unfinished.txt").exists());
    }
}
