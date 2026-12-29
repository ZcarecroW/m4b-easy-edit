//! Chapters: reading both forms that exist, writing both.

use std::io::{Read, Seek, SeekFrom};

use crate::error::Result;
use crate::mp4::{Node, Reader, Track};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub start_ms: u64,
    pub title: String,
}

/// Longest text that is taken from a file.
const LONGEST_TITLE: u32 = 4096;
/// More chapters than any book has.
const MOST_CHAPTERS: usize = 20_000;

/// The text, at most `bytes` long and never cut inside of a character.
pub fn cut(text: &str, bytes: usize) -> &str {
    &text[..text.floor_char_boundary(bytes)]
}

pub fn read(
    file: &mut (impl Read + Seek),
    moov: &Node,
    tracks: &[Track],
    audio: &Track,
) -> Result<Vec<Chapter>> {
    let text = tracks
        .iter()
        .find(|t| audio.chapter_tracks.contains(&t.id) && matches!(&t.handler, b"text" | b"sbtl" | b"subt"))
        .map(|track| read_track(file, track))
        .transpose()?
        .unwrap_or_default();
    let list = moov.path(&[b"udta", b"chpl"]).map(|n| read_list(n.bytes())).unwrap_or_default();
    // The list ends after 255 entries, and some programs write a track without titles.
    let titles = |chapters: &[Chapter]| chapters.iter().filter(|c| !c.title.trim().is_empty()).count();
    Ok(if titles(&text) >= titles(&list) && !text.is_empty() { text } else { list })
}

fn read_track(file: &mut (impl Read + Seek), track: &Track) -> Result<Vec<Chapter>> {
    let mut time = 0u64;
    let mut starts = Vec::new();
    'all: for (count, length) in &track.durations {
        for _ in 0..*count {
            if starts.len() >= MOST_CHAPTERS {
                break 'all;
            }
            starts.push(milliseconds(time.saturating_sub(track.start), track.timescale));
            time = time.saturating_add(u64::from(*length));
        }
    }
    let mut chapters = Vec::new();
    for (start_ms, sample) in starts.into_iter().zip(track.samples(0)) {
        let mut data = vec![0; sample.size.min(LONGEST_TITLE) as usize];
        file.seek(SeekFrom::Start(sample.offset))?;
        file.read_exact(&mut data)?;
        chapters.push(Chapter { start_ms, title: read_title(&data) });
    }
    Ok(chapters)
}

/// Length, then the text: UTF-8, or UTF-16 with a byte order mark (iTunes).
fn read_title(data: &[u8]) -> String {
    let mut reader = Reader(data);
    let length = usize::from(reader.u16().unwrap_or(0));
    let text = &reader.0[..length.min(reader.0.len())];
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = text[2..].as_chunks().0.iter().map(|b| from(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    let title = match text {
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        _ => plain(text),
    };
    clean(&title)
}

/// UTF-8 or, in files of very old programs, one byte per letter.
pub(crate) fn plain(text: &[u8]) -> String {
    match std::str::from_utf8(text) {
        Ok(text) => text.to_owned(),
        Err(_) => text.iter().map(|b| char::from(*b)).collect(),
    }
}

/// One line without control characters.
fn clean(title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    title.trim().to_owned()
}

/// Nero's list. The times are units of 100 ns.
fn read_list(data: &[u8]) -> Vec<Chapter> {
    let read = || -> Result<Vec<Chapter>> {
        let mut reader = Reader(data);
        // One byte says how many there are. mp4v2 (mp4chaps) counts beyond 255 with the three bytes before it.
        let before = if reader.version()? > 0 { reader.u32()? } else { 0 };
        let count = u32::from(reader.u8()?);
        let wide = (before & 0x00ff_ffff) << 8 | count;
        let possible = reader.0.len() / 9;
        let count = if wide as usize <= possible.min(MOST_CHAPTERS) { wide } else { count };
        (0..count)
            .map(|_| {
                let start = reader.u64()?;
                let length = reader.u8()?;
                let title = clean(&plain(reader.take(usize::from(length))?));
                Ok(Chapter { start_ms: start / 10_000, title })
            })
            .collect()
    };
    read().unwrap_or_default()
}

fn milliseconds(time: u64, timescale: u32) -> u64 {
    let time = u128::from(time) * 1000 + u128::from(timescale) / 2;
    u64::try_from(time / u128::from(timescale)).unwrap_or(u64::MAX)
}

/// In order, inside of the book, never two at the same moment, and the first one at the very beginning: a chapter track
/// has no gaps.
pub fn tidy(mut chapters: Vec<Chapter>, duration_ms: u64) -> Vec<Chapter> {
    chapters.sort_by_key(|c| c.start_ms);
    chapters.retain(|c| c.start_ms == 0 || c.start_ms < duration_ms);
    chapters.dedup_by_key(|c| c.start_ms);
    for chapter in &mut chapters {
        chapter.title = clean(&chapter.title);
    }
    if let Some(first) = chapters.first_mut() {
        first.start_ms = 0;
    }
    chapters
}

/// Lengths of the chapters as sample durations in milliseconds.
pub fn durations(chapters: &[Chapter], duration_ms: u64) -> Vec<(u32, u32)> {
    let ends = chapters.iter().skip(1).map(|c| c.start_ms).chain([duration_ms]);
    let length = |(chapter, end): (&Chapter, u64)| {
        u32::try_from(end.saturating_sub(chapter.start_ms)).unwrap_or(u32::MAX)
    };
    chapters.iter().zip(ends).map(|pair| (1, length(pair))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(start_ms: u64, title: &str) -> Chapter {
        Chapter { start_ms, title: title.into() }
    }

    #[test]
    fn titles_of_all_kinds() {
        assert_eq!(read_title(b"\0\x09Gr\xc3\xb6\xc3\x9fe 1rest"), "Größe 1");
        assert_eq!(read_title(&[0, 6, 0xfe, 0xff, 0, 0xc4, 0, b'h']), "Äh");
        assert_eq!(read_title(&[0, 6, 0xff, 0xfe, 0xc4, 0, b'h', 0]), "Äh");
        // broken lengths do not matter
        assert_eq!(read_title(b"\xff\xffshort"), "short");
        assert_eq!(read_title(b"\0"), "");
        assert_eq!(read_title(&[0, 2, 0xfe, 0xff]), "");
    }

    #[test]
    fn cutting_keeps_characters_whole() {
        assert_eq!(cut("Größe", 3), "Gr");
        assert_eq!(cut("Größe", 4), "Grö");
        assert_eq!(cut("kurz", 255), "kurz");
    }

    #[test]
    fn tidying() {
        let chapters =
            vec![chapter(9000, "late"), chapter(700, " one\n"), chapter(700, "twin"), chapter(5000, "two")];
        assert_eq!(tidy(chapters, 9000), vec![chapter(0, "one"), chapter(5000, "two")]);
        assert_eq!(durations(&[chapter(0, "a"), chapter(5000, "b")], 9000), vec![(1, 5000), (1, 4000)]);
        assert_eq!(tidy(Vec::new(), 10), Vec::new());
    }

    #[test]
    fn damaged_lists_are_ignored() {
        assert_eq!(read_list(&[]), Vec::new());
        assert_eq!(read_list(&[1, 0, 0, 0, 0, 0, 0, 0, 200, 1, 2, 3]), Vec::new());
        // 300 of them, as mp4v2 writes it, and the same number of bytes with a count that makes no sense
        let entries =
            |n: u64| (0..n).flat_map(|i| [&(i * 10_000_000).to_be_bytes()[..], &[1, b'x']].concat());
        for (head, wanted) in [([0, 0, 0, 1, 44], 300), ([0, 9, 9, 9, 3], 3), ([0, 0, 0, 0, 3], 3)] {
            let data: Vec<u8> = [1, 0, 0, 0].into_iter().chain(head).chain(entries(wanted)).collect();
            let list = read_list(&data);
            assert_eq!((list.len() as u64, list[2].start_ms), (wanted, 2000));
        }
    }
}
