//! One track: what it holds, and where each of its samples lies in the file.

use super::node::{Kind, Node, Reader, name, parse_nodes};
use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Codec {
    /// All kinds of AAC, with their AudioSpecificConfig.
    Aac(Vec<u8>),
    /// Apple Lossless, with its "magic cookie".
    Alac(Vec<u8>),
    /// FLAC, with its STREAMINFO.
    Flac(Vec<u8>),
    Mp3,
    /// Nothing here can decode it. Details and chapters can still be edited.
    Other(String),
    /// Copy-protected.
    Protected(String),
}

/// Sizes of the samples: many of them are equal in some formats.
#[derive(Debug, Clone, PartialEq)]
enum Sizes {
    Same { size: u32, count: u32 },
    Each(Vec<u32>),
}

/// Samples that lie behind each other.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Chunk {
    first_sample: u32,
    offset: u64,
    /// Which of the track's descriptions (`stsd`) belongs to these samples, from 1 on.
    description: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// Position of its `trak` in `moov`.
    pub index: usize,
    pub id: u32,
    pub enabled: bool,
    /// `soun`, `text`, `vide` …
    pub handler: Kind,
    /// Units per second of all times here.
    pub timescale: u32,
    /// Runs of samples with the same length: (count, length).
    pub durations: Vec<(u32, u32)>,
    /// Start points (0-based), if not every sample is one.
    pub sync: Option<Vec<u32>>,
    /// Where the recording begins within the track, and how long it is if the file says so.
    pub start: u64,
    pub length: Option<u64>,
    /// Tracks that hold chapters for this one.
    pub chapter_tracks: Vec<u32>,
    sizes: Sizes,
    chunks: Vec<Chunk>,
}

/// Position and size of one sample in the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
}

/// Larger than any packet of any audio format in here.
const LARGEST_SAMPLE: u32 = 64 << 20;

impl Track {
    pub fn read(trak: &Node, index: usize, movie_timescale: u32, file_length: u64) -> Result<Track> {
        let missing = |what: &str| Error::damaged(format!("a track has no \"{what}\""));
        let mut tkhd = Reader(trak.child(b"tkhd").ok_or_else(|| missing("tkhd"))?.bytes());
        let head = tkhd.array::<4>()?;
        tkhd.take(if head[0] == 0 { 8 } else { 16 })?;
        let id = tkhd.u32()?;

        let mdia = trak.child(b"mdia").ok_or_else(|| missing("mdia"))?;
        let mut mdhd = Reader(mdia.child(b"mdhd").ok_or_else(|| missing("mdhd"))?.bytes());
        let version = mdhd.version()?;
        mdhd.take(if version == 0 { 8 } else { 16 })?;
        let timescale = mdhd.u32()?;
        if timescale == 0 {
            return Err(Error::damaged("a track without a clock"));
        }
        let mut hdlr = Reader(mdia.child(b"hdlr").ok_or_else(|| missing("hdlr"))?.bytes());
        hdlr.take(8)?;
        let handler = hdlr.array()?;

        let stbl = mdia.path(&[b"minf", b"stbl"]).ok_or_else(|| missing("stbl"))?;
        let sizes = read_sizes(stbl)?;
        let count = sizes.count();
        let chunks = read_chunks(stbl, count)?;
        let (start, length) = read_edits(trak, movie_timescale, timescale)?;
        let track = Track {
            index,
            id,
            enabled: head[3] & 1 == 1,
            handler,
            timescale,
            durations: read_durations(stbl)?,
            sync: read_sync(stbl)?,
            start,
            length,
            chapter_tracks: read_chapter_tracks(trak)?,
            sizes,
            chunks,
        };
        track.check(file_length)?;
        Ok(track)
    }

    /// Every sample has to lie inside of the file. Whole chunks at once: a table may claim billions of samples.
    fn check(&self, file_length: u64) -> Result<()> {
        // Chunks that all lie at the same place would make a file of any size out of a small one.
        if self.bytes() > file_length {
            return Err(Error::damaged("the index claims more sound than the file has"));
        }
        for (i, chunk) in self.chunks.iter().enumerate() {
            let next = self.chunks.get(i + 1).map_or(self.count(), |next| next.first_sample);
            let end = chunk.offset.checked_add(self.sum(chunk.first_sample, next));
            if end.is_none_or(|end| end > file_length) {
                return Err(Error::damaged("the index points behind the end of the file"));
            }
        }
        let largest = match &self.sizes {
            Sizes::Same { size, .. } => *size,
            Sizes::Each(sizes) => sizes.iter().copied().max().unwrap_or(0),
        };
        if largest > LARGEST_SAMPLE { Err(Error::damaged("a packet is far too large")) } else { Ok(()) }
    }

    /// Bytes of the samples from `from` up to `to`.
    fn sum(&self, from: u32, to: u32) -> u64 {
        match &self.sizes {
            Sizes::Same { size, .. } => u64::from(*size) * u64::from(to - from),
            Sizes::Each(sizes) => sizes[from as usize..to as usize].iter().map(|s| u64::from(*s)).sum(),
        }
    }
    pub fn count(&self) -> u32 {
        self.sizes.count()
    }

    fn size(&self, index: u32) -> u32 {
        match &self.sizes {
            Sizes::Same { size, .. } => *size,
            Sizes::Each(sizes) => sizes[index as usize],
        }
    }

    /// The samples from `from` on, in order.
    pub fn samples(&self, from: u32) -> impl Iterator<Item = Sample> + '_ {
        let mut chunk = self.chunks.partition_point(|c| c.first_sample <= from).saturating_sub(1);
        let mut offset = self.chunks.get(chunk).map_or(0, |c| c.offset + self.sum(c.first_sample, from));
        (from..self.count()).map(move |index| {
            while let Some(next) = self.chunks.get(chunk + 1)
                && next.first_sample <= index
            {
                chunk += 1;
                offset = next.offset;
            }
            let size = self.size(index);
            let sample = Sample { offset, size };
            offset += u64::from(size);
            sample
        })
    }

    /// The samples in new chunks of at most `per_chunk`: the first sample of each, and its description. A chunk has only one.
    pub fn groups(&self, per_chunk: u32) -> Vec<(u32, u32)> {
        let per_chunk = per_chunk.max(self.count() >> 20).max(1);
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        for (i, chunk) in self.chunks.iter().enumerate() {
            let next = self.chunks.get(i + 1).map_or(self.count(), |next| next.first_sample);
            match runs.last_mut() {
                Some((_, end, description)) if *description == chunk.description => *end = next,
                _ => runs.push((chunk.first_sample, next, chunk.description)),
            }
        }
        let split = |(from, to, description): (u32, u32, u32)| {
            (from..to).step_by(per_chunk as usize).map(move |first| (first, description))
        };
        runs.into_iter().flat_map(split).collect()
    }

    /// The descriptions that are really used.
    pub fn descriptions(&self) -> Vec<u32> {
        let mut all: Vec<u32> = self.chunks.iter().map(|c| c.description).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Bytes of all samples together.
    pub fn bytes(&self) -> u64 {
        self.sum(0, self.count())
    }

    /// Length of all samples together, in units of `timescale`.
    pub fn duration(&self) -> u64 {
        self.durations
            .iter()
            .fold(0, |sum, (count, length)| sum.saturating_add(u64::from(*count) * u64::from(*length)))
    }

    /// The last start point at or before this sample.
    pub fn sync_before(&self, index: u32) -> u32 {
        match &self.sync {
            None => index,
            Some(sync) => sync[..sync.partition_point(|s| *s <= index)].last().copied().unwrap_or(0),
        }
    }
}

impl Sizes {
    fn count(&self) -> u32 {
        match self {
            Sizes::Same { count, .. } => *count,
            Sizes::Each(sizes) => sizes.len() as u32,
        }
    }
}

fn read_sizes(stbl: &Node) -> Result<Sizes> {
    if let Some(stsz) = stbl.child(b"stsz") {
        let mut reader = Reader(stsz.bytes());
        reader.version()?;
        let size = reader.u32()?;
        if size != 0 {
            return Ok(Sizes::Same { size, count: reader.u32()? });
        }
        let count = reader.count(4)?;
        return Ok(Sizes::Each((0..count).map(|_| reader.u32()).collect::<Result<_>>()?));
    }
    let stz2 = stbl.child(b"stz2").ok_or_else(|| Error::damaged("a track without sample sizes"))?;
    let mut reader = Reader(stz2.bytes());
    reader.version()?;
    let bits = reader.u32()? & 0xff;
    let count = reader.u32()? as usize;
    let table = reader.0;
    let sizes = match bits {
        16 if table.len() / 2 >= count => {
            table.as_chunks().0.iter().take(count).map(|b| u32::from(u16::from_be_bytes(*b))).collect()
        }
        8 if table.len() >= count => table[..count].iter().map(|b| u32::from(*b)).collect(),
        4 if table.len() * 2 >= count => {
            let halves = table.iter().flat_map(|b| [u32::from(b >> 4), u32::from(b & 15)]);
            halves.take(count).collect()
        }
        _ => return Err(Error::damaged("a table is longer than its box")),
    };
    Ok(Sizes::Each(sizes))
}

fn read_chunks(stbl: &Node, samples: u32) -> Result<Vec<Chunk>> {
    let (table, wide) = match (stbl.child(b"stco"), stbl.child(b"co64")) {
        (Some(stco), _) => (stco.bytes(), false),
        (None, Some(co64)) => (co64.bytes(), true),
        (None, None) => return Err(Error::damaged("a track without positions")),
    };
    let mut offsets = Reader(table);
    offsets.version()?;
    let count = offsets.count(if wide { 8 } else { 4 })?;

    let mut stsc =
        Reader(stbl.child(b"stsc").ok_or_else(|| Error::damaged("a track without chunks"))?.bytes());
    stsc.version()?;
    let entries = stsc.count(12)?;
    let mut runs = Vec::with_capacity(entries);
    for _ in 0..entries {
        runs.push((stsc.u32()?, stsc.u32()?, stsc.u32()?));
    }
    let described = stbl
        .child(b"stsd")
        .and_then(|n| n.bytes().get(4..8))
        .map_or(1, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if runs.windows(2).any(|w| w[0].0 >= w[1].0) || (count > 0 && runs.first().is_none_or(|r| r.0 != 1)) {
        return Err(Error::damaged("the chunks are not in order"));
    }

    let mut chunks = Vec::with_capacity(count);
    let mut run = 0;
    let mut sample = 0u32;
    for index in 0..count {
        let offset = if wide { offsets.u64()? } else { u64::from(offsets.u32()?) };
        while runs.get(run + 1).is_some_and(|next| next.0 as usize <= index + 1) {
            run += 1;
        }
        // Some programs count more samples in the chunks than they have sizes for: the sizes decide.
        if sample < samples {
            // a description that does not exist: every program takes the first one then
            let description = Some(runs[run].2).filter(|d| (1..=described).contains(d)).unwrap_or(1);
            chunks.push(Chunk { first_sample: sample, offset, description });
        }
        sample = sample.saturating_add(runs[run].1);
    }
    if sample < samples {
        return Err(Error::damaged("samples without a position"));
    }
    Ok(chunks)
}

fn read_durations(stbl: &Node) -> Result<Vec<(u32, u32)>> {
    let mut reader =
        Reader(stbl.child(b"stts").ok_or_else(|| Error::damaged("a track without times"))?.bytes());
    reader.version()?;
    let count = reader.count(8)?;
    (0..count).map(|_| Ok((reader.u32()?, reader.u32()?))).collect()
}

fn read_sync(stbl: &Node) -> Result<Option<Vec<u32>>> {
    let Some(stss) = stbl.child(b"stss") else {
        return Ok(None);
    };
    let mut reader = Reader(stss.bytes());
    reader.version()?;
    let count = reader.count(4)?;
    let mut sync = (0..count).map(|_| Ok(reader.u32()?.saturating_sub(1))).collect::<Result<Vec<_>>>()?;
    sync.sort_unstable();
    Ok(Some(sync))
}

/// The edit list says which part of the track is the recording. Audio encoders need a run-up that it hides.
fn read_edits(trak: &Node, movie_timescale: u32, timescale: u32) -> Result<(u64, Option<u64>)> {
    let Some(elst) = trak.path(&[b"edts", b"elst"]) else {
        return Ok((0, None));
    };
    let mut reader = Reader(elst.bytes());
    let version = reader.version()?;
    let count = reader.count(if version == 0 { 12 } else { 20 })?;
    let mut parts = Vec::new();
    for _ in 0..count {
        let length = reader.u32_or_u64(version)?;
        let start = reader.u32_or_u64(version)?;
        reader.u32()?;
        let empty = start == if version == 0 { u64::from(u32::MAX) } else { u64::MAX };
        if !empty {
            parts.push((start, length));
        }
    }
    // Real cuts and rearranged parts do not occur in audiobooks: then the whole track counts.
    match parts[..] {
        [(start, length)] => {
            let length = u128::from(length) * u128::from(timescale) / u128::from(movie_timescale.max(1));
            Ok((start, u64::try_from(length).ok().filter(|l| *l > 0)))
        }
        _ => Ok((0, None)),
    }
}

fn read_chapter_tracks(trak: &Node) -> Result<Vec<u32>> {
    let Some(chap) = trak.path(&[b"tref", b"chap"]) else {
        return Ok(Vec::new());
    };
    Ok(chap.bytes().as_chunks().0.iter().map(|id| u32::from_be_bytes(*id)).collect())
}

/// What the audio track holds.
pub fn read_codec(trak: &Node, track: &Track) -> Result<Codec> {
    let used = track.descriptions().into_iter().map(|d| read_description(trak, d));
    let mut codecs = used.collect::<Result<Vec<_>>>()?;
    // Parts of different origin put together without encoding them anew
    if codecs.windows(2).any(|pair| pair[0] != pair[1]) {
        return Ok(Codec::Other("MP4 with several kinds of sound".into()));
    }
    codecs.pop().ok_or_else(|| Error::damaged("a track without a format"))
}

/// `number` counts from 1 on.
fn read_description(trak: &Node, number: u32) -> Result<Codec> {
    let stsd = trak.path(&[b"mdia", b"minf", b"stbl", b"stsd"]);
    let mut reader = Reader(stsd.ok_or_else(|| Error::damaged("a track without a format"))?.bytes());
    reader.version()?;
    reader.u32()?;
    let entry = parse_nodes(reader.0, 0)?
        .into_iter()
        .nth(number.saturating_sub(1) as usize)
        .ok_or_else(|| Error::damaged("a track without a format"))?;
    let kind = entry.kind;
    let mut reader = Reader(entry.bytes());
    reader.take(8)?;
    let version = reader.u16()?;
    reader.take(18)?;
    // QuickTime has longer descriptions than the MP4 standard
    match version {
        1 => reader.take(16).map(drop)?,
        2 => reader.take(36).map(drop)?,
        _ => {}
    }
    let boxes = parse_nodes(reader.0, 0).unwrap_or_default();
    let find = |wanted: &Kind| find(&boxes, wanted, 0);
    Ok(match &kind {
        b"mp4a" => match find(b"esds").as_deref().map(read_esds).transpose()? {
            Some((0x69 | 0x6b, _)) => Codec::Mp3,
            Some((0x40 | 0x66..=0x68, config)) if !config.is_empty() => Codec::Aac(config),
            Some((other, _)) => Codec::Other(format!("MPEG-4 audio {other:#x}")),
            None => return Err(Error::damaged("the description of the sound is missing")),
        },
        b"alac" => match find(b"alac") {
            // version and flags, then the cookie
            Some(cookie) if cookie.len() > 4 => Codec::Alac(cookie[4..].to_vec()),
            _ => return Err(Error::damaged("the description of the sound is missing")),
        },
        b"fLaC" => match find(b"dfLa") {
            // version and flags, head of the metadata block, then STREAMINFO
            Some(info) if info.len() >= 42 => Codec::Flac(info[8..42].to_vec()),
            _ => return Err(Error::damaged("the description of the sound is missing")),
        },
        b".mp3" => Codec::Mp3,
        b"enca" | b"drms" | b"aavd" | b"aaxc" => Codec::Protected(name(kind)),
        b"Opus" => Codec::Other("Opus".into()),
        b"ec-3" => Codec::Other("Dolby Digital Plus".into()),
        b"ac-3" => Codec::Other("Dolby Digital".into()),
        b"ac-4" => Codec::Other("Dolby AC-4".into()),
        _ => Codec::Other(name(kind)),
    })
}

/// The box itself or, in QuickTime's way, inside of a `wave` box.
fn find(boxes: &[Node], wanted: &Kind, depth: usize) -> Option<Vec<u8>> {
    if let Some(found) = boxes.iter().find(|b| b.kind == *wanted) {
        return Some(found.bytes().to_vec());
    }
    let wave = boxes.iter().find(|b| b.kind == *b"wave" && depth == 0)?;
    find(&parse_nodes(wave.bytes(), 0).ok()?, wanted, depth + 1)
}

/// Object type and AudioSpecificConfig out of the nested descriptors of MPEG-4.
fn read_esds(data: &[u8]) -> Result<(u8, Vec<u8>)> {
    let mut reader = Reader(data);
    reader.version()?;
    let mut es = descriptor(&mut reader, 3)?;
    es.u16()?;
    let flags = es.u8()?;
    if flags & 0x80 != 0 {
        es.u16()?;
    }
    if flags & 0x40 != 0 {
        let length = es.u8()?;
        es.take(usize::from(length))?;
    }
    if flags & 0x20 != 0 {
        es.u16()?;
    }
    let mut config = descriptor(&mut es, 4)?;
    let object_type = config.u8()?;
    config.take(12)?;
    let specific = descriptor(&mut config, 5).map(|d| d.0.to_vec()).unwrap_or_default();
    Ok((object_type, specific))
}

fn descriptor<'a>(reader: &mut Reader<'a>, wanted: u8) -> Result<Reader<'a>> {
    loop {
        let tag = reader.u8()?;
        let mut length = 0usize;
        for _ in 0..4 {
            let byte = reader.u8()?;
            length = length << 7 | usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        // Some programs state a length that is a little too long.
        let body = reader.take(length.min(reader.0.len()))?;
        if tag == wanted {
            return Ok(Reader(body));
        }
    }
}
