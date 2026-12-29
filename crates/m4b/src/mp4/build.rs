//! New boxes: sample tables, the description of AAC, the chapter track.
//!
//! The chapter track is laid out byte for byte the way FFmpeg does it, because Apple's programs, Android and the usual
//! audiobook players are known to accept that.

use super::node::Node;

/// What the sample tables of a track say.
pub struct Table<'a> {
    /// Runs of samples with the same length.
    pub durations: &'a [(u32, u32)],
    pub sizes: &'a [u32],
    /// Samples in each chunk; the last chunk may hold fewer.
    pub per_chunk: u32,
    /// Start points (0-based) if not every sample is one.
    pub sync: Option<&'a [u32]>,
}

fn table(entries: usize, values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut out = (entries as u32).to_be_bytes().to_vec();
    out.extend(values.into_iter().flat_map(u32::to_be_bytes));
    out
}

pub fn stts(durations: &[(u32, u32)]) -> Node {
    Node::full(b"stts", 0, 0, &table(durations.len(), durations.iter().flat_map(|d| [d.0, d.1])))
}

pub fn stss(sync: &[u32]) -> Node {
    Node::full(b"stss", 0, 0, &table(sync.len(), sync.iter().map(|s| s + 1)))
}

pub fn stsz(sizes: &[u32]) -> Node {
    let mut rest = vec![0; 4];
    rest.extend(table(sizes.len(), sizes.iter().copied()));
    Node::full(b"stsz", 0, 0, &rest)
}

/// Chunks of the same size, all with the first description: the first sample of each, and the 1.
pub fn even_chunks(samples: u32, per_chunk: u32) -> Vec<(u32, u32)> {
    (0..samples).step_by(per_chunk.max(1) as usize).map(|first| (first, 1)).collect()
}

/// `chunks`: the first sample of each, and which description it has.
pub fn stsc(chunks: &[(u32, u32)], samples: u32) -> Node {
    let mut runs: Vec<[u32; 3]> = Vec::new();
    for (i, (first, description)) in chunks.iter().enumerate() {
        let count = chunks.get(i + 1).map_or(samples, |next| next.0) - first;
        if runs.last().is_none_or(|run| run[1..] != [count, *description]) {
            runs.push([i as u32 + 1, count, *description]);
        }
    }
    Node::full(b"stsc", 0, 0, &table(runs.len(), runs.concat()))
}

/// `wide` for files over 4 GB.
pub fn chunk_offsets(offsets: &[u64], wide: bool) -> Node {
    let mut rest = (offsets.len() as u32).to_be_bytes().to_vec();
    if wide {
        rest.extend(offsets.iter().flat_map(|o| o.to_be_bytes()));
        Node::full(b"co64", 0, 0, &rest)
    } else {
        rest.extend(offsets.iter().flat_map(|o| (*o as u32).to_be_bytes()));
        Node::full(b"stco", 0, 0, &rest)
    }
}

/// "The recording is `length` long (clock of the movie) and starts at `start` (clock of the track)."
pub fn edts(length: u64, start: u64) -> Node {
    let mut rest = 1u32.to_be_bytes().to_vec();
    let version = u8::from(length > u64::from(u32::MAX) || start > i32::MAX as u64);
    if version == 0 {
        rest.extend((length as u32).to_be_bytes());
        rest.extend((start as u32).to_be_bytes());
    } else {
        rest.extend(length.to_be_bytes());
        rest.extend(start.to_be_bytes());
    }
    rest.extend(0x0001_0000u32.to_be_bytes());
    Node::nodes(b"edts", vec![Node::full(b"elst", version, 0, &rest)])
}

pub fn mdhd(timescale: u32, duration: u64, language: [u8; 2]) -> Node {
    let version = u8::from(duration > u64::from(u32::MAX));
    let mut rest = vec![0; if version == 0 { 8 } else { 16 }];
    rest.extend(timescale.to_be_bytes());
    if version == 0 {
        rest.extend((duration as u32).to_be_bytes());
    } else {
        rest.extend(duration.to_be_bytes());
    }
    rest.extend(language);
    rest.extend([0, 0]);
    Node::full(b"mdhd", version, 0, &rest)
}

/// Writes a new duration into an `mvhd` (field after the clock) or a `tkhd` (field after track id and a gap).
/// A duration that needs 64 bits in a box made for 32 becomes "unknown".
pub fn set_duration(node: &mut Node, duration: u64) {
    let gap = if node.kind == *b"mvhd" { 4 } else { 8 };
    let super::node::Body::Data(data) = &mut node.body else {
        return;
    };
    let version = data.first().copied().unwrap_or(0);
    let (at, wide) = if version == 0 { (12 + gap, false) } else { (20 + gap, true) };
    if wide {
        if let Some(field) = data.get_mut(at..at + 8) {
            field.copy_from_slice(&duration.to_be_bytes());
        }
    } else if let Some(field) = data.get_mut(at..at + 4) {
        field.copy_from_slice(&u32::try_from(duration).unwrap_or(u32::MAX).to_be_bytes());
    }
}

/// Description of an AAC track.
pub fn stsd_aac(config: &[u8], sample_rate: u32, channels: u16, average: u32, largest_packet: u32) -> Node {
    let mut specific = vec![5];
    specific.extend(length(config.len()));
    specific.extend(config);

    // MPEG-4 audio; stream type audio, "up" bit unused, reserved bit set
    let mut decoder = vec![0x40, 0x15];
    decoder.extend(&largest_packet.to_be_bytes()[1..]);
    decoder.extend(average.to_be_bytes());
    decoder.extend(average.to_be_bytes());
    decoder.extend(specific);

    let mut es = vec![0, 0, 0];
    es.push(4);
    es.extend(length(decoder.len()));
    es.extend(decoder);
    es.extend([6, 0x80, 0x80, 0x80, 1, 2]);

    let mut esds = vec![3];
    esds.extend(length(es.len()));
    esds.extend(es);

    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0; 8]);
    entry.extend(channels.to_be_bytes());
    entry.extend(16u16.to_be_bytes());
    entry.extend([0; 4]);
    // 16.16; rates above 65535 do not fit and are written as 0, the AudioSpecificConfig has the real one
    entry.extend(u16::try_from(sample_rate).unwrap_or(0).to_be_bytes());
    entry.extend([0; 2]);
    entry.extend(Node::full(b"esds", 0, 0, &esds).to_bytes());

    let mut rest = 1u32.to_be_bytes().to_vec();
    rest.extend(Node::data(b"mp4a", entry).to_bytes());
    Node::full(b"stsd", 0, 0, &rest)
}

/// Lengths in MPEG-4 descriptors, always with 4 bytes as everybody writes them.
fn length(n: usize) -> [u8; 4] {
    let part = |shift: u32| (n >> shift) as u8 & 0x7f;
    [part(21) | 0x80, part(14) | 0x80, part(7) | 0x80, part(0)]
}

/// "After a jump, start one packet earlier": classic AAC overlaps with the packet before.
pub fn roll_groups(samples: usize) -> [Node; 2] {
    let mut sgpd = b"roll".to_vec();
    sgpd.extend(2u32.to_be_bytes());
    sgpd.extend(1u32.to_be_bytes());
    sgpd.extend((-1i16).to_be_bytes());
    let mut sbgp = b"roll".to_vec();
    sbgp.extend(table(1, [samples as u32, 1]));
    [Node::full(b"sgpd", 1, 0, &sgpd), Node::full(b"sbgp", 0, 0, &sbgp)]
}

/// The boxes of `stbl` that depend on where the samples are.
pub fn sample_table(table: &Table, offsets: &[u64], wide: bool) -> Vec<Node> {
    let mut nodes = vec![stts(table.durations)];
    if let Some(sync) = table.sync {
        nodes.push(stss(sync));
    }
    let samples = table.sizes.len() as u32;
    nodes.push(stsc(&even_chunks(samples, table.per_chunk), samples));
    nodes.push(stsz(table.sizes));
    nodes.push(chunk_offsets(offsets, wide));
    nodes
}

/// A text track with one sample per chapter. Its clock runs in milliseconds.
pub fn chapter_track(id: u32, movie_duration: u64, duration_ms: u64, stbl: Vec<Node>) -> Node {
    let mut tkhd = vec![0; 8];
    tkhd.extend(id.to_be_bytes());
    tkhd.extend([0; 4]);
    tkhd.extend(u32::try_from(movie_duration).unwrap_or(u32::MAX).to_be_bytes());
    tkhd.extend([0; 16]);
    for value in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000, 0, 0] {
        tkhd.extend(value.to_be_bytes());
    }
    let mut hdlr = vec![0; 4];
    hdlr.extend(b"text");
    hdlr.extend([0; 12]);
    hdlr.extend(b"SubtitleHandler\0");
    let gmin = [0x00, 0x40, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00, 0, 0, 0, 0];
    let mut text = vec![0, 1];
    text.extend([0; 14]);
    text.extend([0, 1]);
    text.extend([0; 14]);
    text.extend([0x40, 0, 0, 0]);
    let mut dref = 1u32.to_be_bytes().to_vec();
    dref.extend(Node::full(b"url ", 0, 1, &[]).to_bytes());
    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0, 0, 0, 1]);
    entry.extend([0; 18]);
    entry.extend([0, 1]);
    entry.extend([0; 6]);
    entry.extend([0, 0, 0, 13]);
    entry.extend(b"ftab");
    entry.extend([0, 1, 0, 1, 0]);
    let mut stsd = 1u32.to_be_bytes().to_vec();
    stsd.extend(Node::data(b"text", entry).to_bytes());
    let mut tables = vec![Node::full(b"stsd", 0, 0, &stsd)];
    tables.extend(stbl);
    Node::nodes(
        b"trak",
        vec![
            // in the movie, but not a track to play
            Node::full(b"tkhd", 0, 2, &tkhd),
            edts(movie_duration, 0),
            Node::nodes(
                b"mdia",
                vec![
                    mdhd(1000, duration_ms, [0, 0]),
                    Node::full(b"hdlr", 0, 0, &hdlr),
                    Node::nodes(
                        b"minf",
                        vec![
                            Node::data(
                                b"gmhd",
                                [
                                    Node::full(b"gmin", 0, 0, &gmin).to_bytes(),
                                    Node::data(b"text", text).to_bytes(),
                                ]
                                .concat(),
                            ),
                            Node::data(b"dinf", Node::full(b"dref", 0, 0, &dref).to_bytes()),
                            Node::nodes(b"stbl", tables),
                        ],
                    ),
                ],
            ),
        ],
    )
}

/// One sample of the chapter track: the title and the remark that it is UTF-8. Without that remark Apple reads umlauts
/// as MacRoman.
pub fn chapter_sample(title: &str) -> Vec<u8> {
    let title = crate::chapters::cut(title, 1000);
    let mut out = (title.len() as u16).to_be_bytes().to_vec();
    out.extend(title.as_bytes());
    out.extend([0, 0, 0, 12]);
    out.extend(b"encd");
    out.extend([0, 0, 1, 0]);
    out
}

/// The second copy of the chapters, for players that do not know chapter tracks. The count is one byte, so there is
/// room for 255: FFmpeg and most players stop there, others would read nonsense.
pub fn chpl<'a>(chapters: impl ExactSizeIterator<Item = (u64, &'a str)>) -> Node {
    let count = chapters.len().min(255);
    let mut rest = vec![0, 0, 0, 0, count as u8];
    for (start_ms, title) in chapters.take(count) {
        let title = crate::chapters::cut(title, 255);
        rest.extend((start_ms * 10_000).to_be_bytes());
        rest.push(title.len() as u8);
        rest.extend(title.as_bytes());
    }
    Node::full(b"chpl", 1, 0, &rest)
}
