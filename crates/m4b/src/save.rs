//! Writing a book: a complete new file beside the old one, checked before it gets its name.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use tempfile::NamedTempFile;

use crate::book::Book;
use crate::chapters::{self, Chapter};
use crate::convert::Conversion;
use crate::error::{Error, Result};
use crate::mp4::build::{self, Table};
use crate::mp4::node::Body;
use crate::mp4::{Node, Track};
use crate::tags::{Cover, Details, Tags};
use crate::work::Control;

/// Unfinished files begin with this. The app removes left-over ones.
pub const UNFINISHED: &str = ".m4b-easy-edit-";
/// Beyond this size positions need 64 bits. A little below the real limit: the size is only estimated.
const WIDE_FROM: u64 = 3 << 30;
/// Empty space behind the index: other programs can add a word to the details without moving everything.
const SPARE: u64 = 2048;

/// What is to be different. `None` = as it is.
#[derive(Default)]
pub struct Changes<'a> {
    pub details: Option<Details>,
    /// `Some(None)` removes the picture.
    pub cover: Option<Option<Cover>>,
    pub chapters: Option<Vec<Chapter>>,
    pub sound: Option<Conversion<'a>>,
}

/// A finished, checked file that still needs its name.
#[derive(Debug)]
pub struct Finished {
    file: NamedTempFile,
    pub bytes: u64,
    /// Packets of the original that could not be read and are silent now.
    pub damaged: u32,
}

impl Finished {
    /// Gives the file its name. With `overwrite` an existing file is replaced.
    pub fn name(self, target: &Path, overwrite: bool) -> Result<()> {
        self.put(target, overwrite).map_err(|(_, e)| e)
    }

    /// Like [`Finished::name`] without overwriting; on failure the file comes back and can get another name.
    #[allow(clippy::result_large_err)]
    pub fn try_name(self, target: &Path) -> std::result::Result<(), (Self, Error)> {
        self.put(target, false)
    }

    #[allow(clippy::result_large_err)]
    fn put(self, target: &Path, overwrite: bool) -> std::result::Result<(), (Self, Error)> {
        let Self { mut file, bytes, damaged } = self;
        let mut wait = std::time::Duration::from_millis(20);
        loop {
            let result = if overwrite { file.persist(target) } else { file.persist_noclobber(target) };
            match result {
                Ok(_) => return Ok(()),
                // A virus scanner or an indexer looks at the target for a moment.
                Err(e)
                    if e.error.kind() == std::io::ErrorKind::PermissionDenied && wait.as_millis() < 1000 =>
                {
                    file = e.file;
                    std::thread::sleep(wait);
                    wait *= 2;
                }
                Err(e) => return Err((Self { file: e.file, bytes, damaged }, e.error.into())),
            }
        }
    }
}
/// Where the samples of a track in the new file come from.
enum Samples<'a> {
    Copied(&'a Track),
    Encoded(&'a Conversion<'a>),
    Titles(Vec<Vec<u8>>),
}

struct OutTrack<'a> {
    trak: Node,
    samples: Samples<'a>,
    per_chunk: u32,
}

impl OutTrack<'_> {
    fn count(&self) -> usize {
        match &self.samples {
            Samples::Copied(track) => track.count() as usize,
            Samples::Encoded(conversion) => conversion.packets as usize,
            Samples::Titles(titles) => titles.len(),
        }
    }
}

/// What is known about the samples once they are written.
#[derive(Default)]
struct Written {
    sizes: Vec<u32>,
    chunks: Vec<u64>,
    sync: Vec<u32>,
}

/// Writes the new file into `folder`. `program` is noted as the encoder if the sound is new.
pub fn save(
    book: &Book,
    changes: &Changes,
    folder: &Path,
    program: &str,
    control: &Control,
) -> Result<Finished> {
    book.check_unchanged()?;
    let mut temporary = tempfile::Builder::new().prefix(UNFINISHED).suffix(".part").tempfile_in(folder)?;
    let damaged = write(book, changes, program, temporary.as_file_mut(), control)?;
    temporary.as_file().sync_all()?;
    book.check_unchanged()?;
    let bytes = temporary.as_file().metadata()?.len();
    check(book, changes, temporary.path())?;
    Ok(Finished { file: temporary, bytes, damaged })
}

fn write(book: &Book, changes: &Changes, program: &str, file: &mut File, control: &Control) -> Result<u32> {
    let (moov, tracks) = plan(book, changes, program)?;
    let brand = if book.brand.is_empty() { b"M4A \0\0\0\0M4A mp42isom".to_vec() } else { book.brand.clone() };
    let ftyp = Node::data(b"ftyp", brand);

    // The size of the index is known before its content: it depends only on the number of samples.
    let empty: Vec<Written> = tracks.iter().map(blank).collect();
    let estimate = match &changes.sound {
        Some(conversion) => conversion.bytes(),
        None => 0,
    } + book.file_size;
    let wide = estimate > WIDE_FROM;
    let reserved = with_tables(&moov, &tracks, &empty, wide).size() + SPARE;
    let mdat = ftyp.size() + reserved;

    file.seek(SeekFrom::Start(0))?;
    let mut out = BufWriter::with_capacity(1 << 20, &mut *file);
    out.write_all(&ftyp.to_bytes())?;
    free_space(&mut out, reserved)?;
    // always the long form, its size is filled in at the end
    out.write_all(&[0, 0, 0, 1, b'm', b'd', b'a', b't'])?;
    out.write_all(&[0; 8])?;
    let mut position = mdat + 16;

    let mut damaged = 0;
    let mut written = Vec::new();
    let mut original = BufReader::with_capacity(1 << 20, File::open(&book.path)?);
    for track in &tracks {
        let mut done = Written::default();
        let mut put = |data: &[u8], sync: bool| -> Result<()> {
            let index = done.sizes.len() as u32;
            if index.is_multiple_of(track.per_chunk) {
                done.chunks.push(position);
            }
            if sync {
                done.sync.push(index);
            }
            done.sizes.push(data.len() as u32);
            position += data.len() as u64;
            Ok(out.write_all(data)?)
        };
        match &track.samples {
            Samples::Titles(titles) => titles.iter().try_for_each(|title| put(title, true))?,
            Samples::Encoded(conversion) => {
                damaged = conversion.run(control, |packet| put(&packet.data, packet.sync))?.damaged;
            }
            Samples::Copied(source) => {
                let total = source.count().max(1);
                let mut place = original.stream_position()?;
                let mut data = Vec::new();
                for (index, sample) in source.samples(0).enumerate() {
                    if index % 4096 == 0 {
                        control.check()?;
                        (control.progress)(index as f32 / total as f32);
                    }
                    original.seek_relative(sample.offset as i64 - place as i64)?;
                    data.resize(sample.size as usize, 0);
                    original.read_exact(&mut data)?;
                    place = sample.offset + u64::from(sample.size);
                    put(&data, false)?;
                }
            }
        }
        written.push(done);
    }
    out.flush()?;
    drop(out);

    if !wide && position > u64::from(u32::MAX) {
        return Err(Error::Check("larger than announced".into()));
    }
    let index = with_tables(&moov, &tracks, &written, wide).to_bytes();
    let left = reserved.checked_sub(index.len() as u64).filter(|l| *l >= 8);
    let left = left.ok_or_else(|| Error::Check("the index does not fit into its place".into()))?;
    file.seek(SeekFrom::Start(ftyp.size()))?;
    file.write_all(&index)?;
    free_space(file, left)?;
    file.seek(SeekFrom::Start(mdat + 8))?;
    file.write_all(&(position - mdat).to_be_bytes())?;
    (control.progress)(1.0);
    Ok(damaged)
}

fn free_space(out: &mut impl Write, size: u64) -> Result<()> {
    out.write_all(&(size as u32).to_be_bytes())?;
    out.write_all(b"free")?;
    std::io::copy(&mut std::io::repeat(0).take(size - 8), out)?;
    Ok(())
}

/// Tables with the right number of entries and nothing in them.
fn blank(track: &OutTrack) -> Written {
    let count = track.count();
    let sync = match &track.samples {
        Samples::Encoded(conversion) => vec![0; conversion.most_start_points()],
        _ => Vec::new(),
    };
    Written { sizes: vec![0; count], chunks: vec![0; count.div_ceil(track.per_chunk as usize)], sync }
}

/// The new index without the tables that say where the samples are, and the tracks of the new file.
fn plan<'a>(book: &'a Book, changes: &'a Changes<'a>, program: &str) -> Result<(Node, Vec<OutTrack<'a>>)> {
    let mut moov = book.moov.clone();
    let mut tags = Tags::read(&moov)?;
    if let Some(details) = &changes.details {
        tags.set_details(details);
    }
    if let Some(cover) = &changes.cover {
        tags.set_cover(cover.clone());
    }
    if changes.sound.is_some() {
        tags.set_encoder(program);
    }
    tags.write(&mut moov)?;

    let audio = book.audio();
    let text = |t: &&Track| audio.chapter_tracks.contains(&t.id) && t.handler != *b"vide";
    let has_list = moov.path(&[b"udta", b"chpl"]).is_some();
    let has_track = book.tracks.iter().any(|t| text(&t));
    let chapters = changes.chapters.clone().or_else(|| {
        // Every player finds the chapters if both forms are there.
        (!book.chapters.is_empty() && !(has_list && has_track)).then(|| book.chapters.clone())
    });

    let mut tracks = Vec::new();
    for track in &book.tracks {
        if chapters.is_some() && text(&track) {
            continue;
        }
        let trak = book.moov.children()[track.index].clone();
        let is_audio = track.id == audio.id;
        let samples = match &changes.sound {
            Some(conversion) if is_audio => Samples::Encoded(conversion),
            _ => Samples::Copied(track),
        };
        let per_chunk = match &samples {
            Samples::Encoded(conversion) => conversion.stream.sample_rate / conversion.stream.frame.max(1),
            // about a second, too
            _ if is_audio => track.timescale / track.durations.first().map_or(1, |d| d.1.max(1)),
            _ => track.count(),
        };
        // the sound last: everything else is small and stands at the front
        let at = if is_audio { tracks.len() } else { 0 };
        tracks.insert(at, OutTrack { trak, samples, per_chunk: per_chunk.max(1) });
    }
    if let Some(chapters) = chapters {
        set_chapters(book, &mut moov, &mut tracks, chapters::tidy(chapters, book.duration_ms));
    }
    moov.children_mut().retain(|n| n.kind != *b"trak");
    Ok((moov, tracks))
}

/// Both forms of chapters, or none.
fn set_chapters(book: &Book, moov: &mut Node, tracks: &mut Vec<OutTrack>, chapters: Vec<Chapter>) {
    let id = book.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let kept: Vec<u32> = book
        .audio()
        .chapter_tracks
        .iter()
        .copied()
        .filter(|id| tracks.iter().any(|t| track_id(t) == Some(*id)))
        .collect();
    let mut linked = kept;
    if let Some(udta) = moov.child_mut(b"udta") {
        udta.remove(&[b"chpl"]);
    }
    if !chapters.is_empty() {
        linked.insert(0, id);
        let list = build::chpl(chapters.iter().map(|c| (c.start_ms, c.title.as_str())));
        if moov.child(b"udta").is_none_or(|n| matches!(n.body, Body::Data(_))) {
            moov.put(Node::nodes(b"udta", Vec::new()));
        }
        if let Some(udta) = moov.child_mut(b"udta") {
            udta.put(list);
        }
        let titles: Vec<Vec<u8>> = chapters.iter().map(|c| build::chapter_sample(&c.title)).collect();
        let durations = chapters::durations(&chapters, book.duration_ms);
        let movie = book.duration_ms * u64::from(book.movie_timescale) / 1000;
        let trak = build::chapter_track(id, movie, book.duration_ms, vec![build::stts(&durations)]);
        let count = titles.len() as u32;
        tracks.insert(0, OutTrack { trak, samples: Samples::Titles(titles), per_chunk: count });
        // the next free number stands at the end of the head
        if let Some(Body::Data(mvhd)) = moov.child_mut(b"mvhd").map(|n| &mut n.body)
            && let Some(next) = mvhd.last_chunk_mut::<4>()
        {
            *next = (id + 1).to_be_bytes();
        }
    }
    let audio = book.audio().id;
    if let Some(track) = tracks.iter_mut().find(|t| track_id(t) == Some(audio)) {
        if linked.is_empty() {
            track.trak.remove(&[b"tref"]);
        } else {
            let ids = linked.iter().flat_map(|id| id.to_be_bytes()).collect();
            let tref = Node::nodes(b"tref", vec![Node::data(b"chap", ids)]);
            // behind the edit list, where everybody else writes it
            let nodes = track.trak.children_mut();
            nodes.retain(|n| n.kind != *b"tref");
            let at = nodes.iter().position(|n| n.kind == *b"mdia").unwrap_or(nodes.len());
            nodes.insert(at, tref);
        }
    }
}

fn track_id(track: &OutTrack) -> Option<u32> {
    match &track.samples {
        Samples::Copied(source) => Some(source.id),
        _ => {
            let tkhd = track.trak.child(b"tkhd")?.bytes();
            let at = if tkhd.first() == Some(&0) { 12 } else { 20 };
            Some(u32::from_be_bytes(tkhd.get(at..at + 4)?.try_into().ok()?))
        }
    }
}

/// The complete index.
fn with_tables(moov: &Node, tracks: &[OutTrack], written: &[Written], wide: bool) -> Node {
    let mut moov = moov.clone();
    let mut longest = 0;
    let at = moov.children().iter().position(|n| n.kind == *b"udta").unwrap_or(moov.children().len());
    let mut traks = Vec::new();
    for (track, written) in tracks.iter().zip(written) {
        let mut trak = track.trak.clone();
        let offsets = build::chunk_offsets(&written.chunks, wide);
        let stsz = build::stsz(&written.sizes);
        let stsc = build::stsc(written.sizes.len(), track.per_chunk);
        match &track.samples {
            Samples::Encoded(conversion) => {
                describe_sound(&mut trak, &moov, conversion, written, track.per_chunk, wide)
            }
            Samples::Copied(_) | Samples::Titles(_) => {
                if let Some(stbl) = trak.path_mut(&[b"mdia", b"minf", b"stbl"]) {
                    stbl.remove(&[b"stco", b"co64", b"stz2"]);
                    stbl.put(stsc);
                    stbl.put(stsz);
                    stbl.put(offsets);
                }
            }
        }
        longest = longest.max(movie_duration(&trak));
        traks.push(trak);
    }
    // the sound first: it is the main track
    traks.rotate_right(1);
    moov.children_mut().splice(at..at, traks);
    if let Some(mvhd) = moov.child_mut(b"mvhd") {
        build::set_duration(mvhd, longest);
    }
    moov
}

/// Duration of a track in the clock of the movie.
fn movie_duration(trak: &Node) -> u64 {
    let Some(tkhd) = trak.child(b"tkhd").map(Node::bytes) else {
        return 0;
    };
    let field = |at: usize, size: usize| {
        tkhd.get(at..at + size).map_or(0, |b| b.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
    };
    if tkhd.first() == Some(&0) { field(20, 4) } else { field(28, 8) }
}

fn describe_sound(
    trak: &mut Node,
    moov: &Node,
    conversion: &Conversion,
    written: &Written,
    per_chunk: u32,
    wide: bool,
) {
    let stream = &conversion.stream;
    let clock = moov.child(b"mvhd").map_or(1000, |mvhd| {
        let data = mvhd.bytes();
        let at = if data.first() == Some(&0) { 12 } else { 20 };
        data.get(at..at + 4).map_or(1000, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]).max(1))
    });
    let length = (u128::from(conversion.length) * u128::from(clock) / u128::from(stream.sample_rate)) as u64;
    if let Some(tkhd) = trak.child_mut(b"tkhd") {
        build::set_duration(tkhd, length);
    }
    let edits = build::edts(length, u64::from(stream.delay));
    match trak.child_mut(b"edts") {
        Some(old) => *old = edits,
        None => {
            let nodes = trak.children_mut();
            let at = nodes.iter().position(|n| n.kind == *b"tkhd").map_or(0, |i| i + 1);
            nodes.insert(at, edits);
        }
    }
    let durations = [(conversion.packets, stream.frame)];
    let total = u64::from(conversion.packets) * u64::from(stream.frame);
    if let Some(mdhd) = trak.path_mut(&[b"mdia", b"mdhd"]) {
        let old = mdhd.bytes();
        // the language stands before the last two bytes
        let language = old.len().checked_sub(4).map_or([0x55, 0xc4], |at| [old[at], old[at + 1]]);
        *mdhd = build::mdhd(stream.sample_rate, total, language);
    }
    let bytes: u64 = written.sizes.iter().map(|s| u64::from(*s)).sum();
    let average = (bytes as f64 * 8.0 * f64::from(stream.sample_rate) / total.max(1) as f64) as u32;
    let largest = written.sizes.iter().copied().max().unwrap_or(0);
    let mut tables =
        vec![build::stsd_aac(&stream.config, stream.sample_rate, stream.channels, average, largest)];
    let starts = conversion.has_start_points();
    tables.extend(build::sample_table(
        &Table {
            durations: &durations,
            sizes: &written.sizes,
            per_chunk,
            sync: starts.then_some(&written.sync),
        },
        &written.chunks,
        wide,
    ));
    if !starts {
        tables.extend(build::roll_groups(written.sizes.len()));
    }
    if let Some(stbl) = trak.path_mut(&[b"mdia", b"minf", b"stbl"]) {
        *stbl = Node::nodes(b"stbl", tables);
    }
}

/// Opens the new file like any other and compares.
fn check(book: &Book, changes: &Changes, path: &Path) -> Result<()> {
    let wrong = |what: &str| Err(Error::Check(what.into()));
    let new = Book::open(path).map_err(|e| Error::Check(e.to_string()))?;
    if new.duration_ms.abs_diff(book.duration_ms) > 60 {
        return wrong("the length is different");
    }
    let wanted =
        chapters::tidy(changes.chapters.clone().unwrap_or_else(|| book.chapters.clone()), book.duration_ms);
    if new.chapters.len() != wanted.len() {
        return wrong("chapters are missing");
    }
    let details = changes.details.as_ref().unwrap_or(&book.details);
    let trimmed = |d: &Details| [&d.title, &d.author, &d.narrator, &d.series].map(|s| s.trim().to_owned());
    if trimmed(&new.details) != trimmed(details) {
        return wrong("the details are different");
    }
    match (&changes.sound, &new.sound, &book.sound) {
        (Some(conversion), Ok(sound), _) => {
            if sound.sample_rate != conversion.stream.sample_rate
                || sound.channels != conversion.stream.channels
            {
                return wrong("the sound is different");
            }
            // the end has to be readable, too
            let last = new.source()?.reader()?.read(sound.length.saturating_sub(4096), 4096)?;
            if last.damaged > 0 { wrong("the end of the sound cannot be read") } else { Ok(()) }
        }
        (None, new_sound, old_sound) if new_sound.is_ok() != old_sound.is_ok() => {
            wrong("the sound is different")
        }
        (None, ..) if new.audio().bytes() != book.audio().bytes() => wrong("the sound is different"),
        (Some(_), Err(_), _) => wrong("the sound cannot be read"),
        _ => Ok(()),
    }
}
