//! The boxes of an MP4 file as a tree.
//!
//! Only the boxes on the way to the sample tables are opened, all others stay the bytes they were. That is the point: when
//! a book is saved again, everything the app does not know survives unchanged. No library does that (see docs/decisions.md).

use std::io::{Read, Seek, SeekFrom};

use crate::error::{Error, Result};

pub type Kind = [u8; 4];

/// More than any audiobook needs (100 hours are about 65 MB), less than what would hurt the computer.
const LARGEST_MOOV: u64 = 512 << 20;
const DEEPEST: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Data(Vec<u8>),
    Nodes(Vec<Node>),
}

/// These are opened.
fn holds_nodes(kind: Kind) -> bool {
    matches!(&kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"edts" | b"tref" | b"udta")
}

impl Node {
    pub fn data(kind: &Kind, data: Vec<u8>) -> Self {
        Self { kind: *kind, body: Body::Data(data) }
    }

    /// A box that starts with version and flags.
    pub fn full(kind: &Kind, version: u8, flags: u32, rest: &[u8]) -> Self {
        let mut data = Vec::with_capacity(4 + rest.len());
        data.extend(((u32::from(version) << 24) | (flags & 0x00ff_ffff)).to_be_bytes());
        data.extend(rest);
        Self::data(kind, data)
    }

    pub fn nodes(kind: &Kind, nodes: Vec<Node>) -> Self {
        Self { kind: *kind, body: Body::Nodes(nodes) }
    }

    pub fn children(&self) -> &[Node] {
        match &self.body {
            Body::Nodes(nodes) => nodes,
            Body::Data(_) => &[],
        }
    }

    /// Empty for a box that is not opened.
    pub fn children_mut(&mut self) -> &mut Vec<Node> {
        if let Body::Data(_) = self.body {
            self.body = Body::Nodes(Vec::new());
        }
        match &mut self.body {
            Body::Nodes(nodes) => nodes,
            Body::Data(_) => unreachable!("just replaced"),
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match &self.body {
            Body::Data(data) => data,
            Body::Nodes(_) => &[],
        }
    }

    pub fn child(&self, kind: &Kind) -> Option<&Node> {
        self.children().iter().find(|n| n.kind == *kind)
    }

    pub fn child_mut(&mut self, kind: &Kind) -> Option<&mut Node> {
        match &mut self.body {
            Body::Nodes(nodes) => nodes.iter_mut().find(|n| n.kind == *kind),
            Body::Data(_) => None,
        }
    }

    pub fn path(&self, path: &[&Kind]) -> Option<&Node> {
        path.iter().try_fold(self, |node, kind| node.child(kind))
    }

    pub fn path_mut(&mut self, path: &[&Kind]) -> Option<&mut Node> {
        path.iter().try_fold(self, |node, kind| node.child_mut(kind))
    }

    pub fn remove(&mut self, kinds: &[&Kind]) {
        if let Body::Nodes(nodes) = &mut self.body {
            nodes.retain(|n| !kinds.contains(&&n.kind));
        }
    }

    /// Puts the box in the place of the one of its kind, or at the end.
    pub fn put(&mut self, node: Node) {
        let nodes = self.children_mut();
        match nodes.iter_mut().find(|n| n.kind == node.kind) {
            Some(old) => *old = node,
            None => nodes.push(node),
        }
    }

    pub fn size(&self) -> u64 {
        let inside = match &self.body {
            Body::Data(data) => data.len() as u64,
            Body::Nodes(nodes) => nodes.iter().map(Node::size).sum(),
        };
        inside + if inside + 8 > u64::from(u32::MAX) { 16 } else { 8 }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        let size = self.size();
        match u32::try_from(size) {
            Ok(size) => {
                out.extend(size.to_be_bytes());
                out.extend(self.kind);
            }
            Err(_) => {
                out.extend(1u32.to_be_bytes());
                out.extend(self.kind);
                out.extend(size.to_be_bytes());
            }
        }
        match &self.body {
            Body::Data(data) => out.extend(data),
            Body::Nodes(nodes) => nodes.iter().for_each(|n| n.write(out)),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size() as usize);
        self.write(&mut out);
        out
    }

    fn parse(kind: Kind, data: &[u8], depth: usize) -> Result<Node> {
        if !holds_nodes(kind) {
            return Ok(Self { kind, body: Body::Data(data.to_vec()) });
        }
        match parse_nodes(data, depth + 1) {
            Ok(nodes) => Ok(Self { kind, body: Body::Nodes(nodes) }),
            // Old programs left all sorts of things in here. In that of the whole book (not of a track) are the details: what
            // stands before the nonsense is still good.
            Err(_) if kind == *b"udta" => Ok(match readable_nodes(data, depth + 1).0 {
                nodes if depth == 1 && !nodes.is_empty() => Self { kind, body: Body::Nodes(nodes) },
                _ => Self { kind, body: Body::Data(data.to_vec()) },
            }),
            Err(e) => Err(e),
        }
    }
}

pub fn parse_nodes(mut data: &[u8], depth: usize) -> Result<Vec<Node>> {
    let mut nodes = Vec::new();
    // fewer than 8 bytes: the closing zero of QuickTime, or nothing that means anything
    while data.len() >= 8 {
        let (node, rest) = first_node(data, depth)?;
        nodes.push(node);
        data = rest;
    }
    Ok(nodes)
}

/// The boxes up to the first one that makes no sense, and everything from there on.
pub fn readable_nodes(mut data: &[u8], depth: usize) -> (Vec<Node>, &[u8]) {
    let mut nodes = Vec::new();
    while data.len() >= 8
        && let Ok((node, rest)) = first_node(data, depth)
    {
        nodes.push(node);
        data = rest;
    }
    (nodes, data)
}

/// The box at the beginning, and what stands behind it.
fn first_node(data: &[u8], depth: usize) -> Result<(Node, &[u8])> {
    if depth > DEEPEST {
        return Err(Error::damaged("boxes are nested too deeply"));
    }
    let mut reader = Reader(data);
    let short = reader.u32()?;
    let kind = reader.array()?;
    let (head, size) = match short {
        0 => (8, data.len() as u64),
        1 => (16, reader.u64()?),
        n => (8, u64::from(n)),
    };
    let size = usize::try_from(size).ok().filter(|s| (head..=data.len()).contains(s));
    let size = size.ok_or_else(|| Error::damaged(format!("box {} has an impossible size", name(kind))))?;
    Ok((Node::parse(kind, &data[head..size], depth)?, &data[size..]))
}

/// Readable form of a box or format name.
pub fn name(kind: Kind) -> String {
    kind.iter().map(|b| if b.is_ascii_graphic() { char::from(*b) } else { '.' }).collect()
}

/// Big-endian values from a slice, never past its end.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (head, rest) =
            self.0.split_at_checked(count).ok_or_else(|| Error::damaged("a table ends too early"))?;
        self.0 = rest;
        Ok(head)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    /// 32 bits in version 0 of a box, 64 bits in version 1.
    pub fn u32_or_u64(&mut self, version: u8) -> Result<u64> {
        if version == 0 { Ok(u64::from(self.u32()?)) } else { self.u64() }
    }

    /// Version of a full box; the flags are skipped.
    pub fn version(&mut self) -> Result<u8> {
        Ok(self.array::<4>()?[0])
    }

    /// The number of table entries, checked against the bytes that are there.
    pub fn count(&mut self, entry: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        if count > self.0.len() / entry {
            return Err(Error::damaged("a table is longer than its box"));
        }
        Ok(count)
    }
}

/// The parts of the file: where the sound lies does not matter here, the sample tables say it.
pub struct Layout {
    pub brand: Vec<u8>,
    pub moov: Node,
}

pub fn read_layout(file: &mut (impl Read + Seek)) -> Result<Layout> {
    let length = file.seek(SeekFrom::End(0))?;
    let mut position = 0;
    let mut brand = None;
    let mut moov = None;
    let mut fragments = false;
    while position + 8 <= length {
        file.seek(SeekFrom::Start(position))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let mut reader = Reader(&head);
        let short = reader.u32()?;
        let kind: Kind = reader.array()?;
        let (head_size, size) = match short {
            0 => (8, length - position),
            1 => {
                file.read_exact(&mut head[8..])?;
                (16, Reader(&head[8..]).u64()?)
            }
            n => (8, u64::from(n)),
        };
        if position == 0
            && !matches!(&kind, b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"pnot")
        {
            return Err(Error::NotAnAudiobook("another kind of file"));
        }
        if size < head_size || size > length - position {
            return Err(Error::damaged(format!("it ends in the middle of the part \"{}\"", name(kind))));
        }
        let content = size - head_size;
        match &kind {
            b"ftyp" if content <= 4096 => {
                let mut data = vec![0; content as usize];
                file.read_exact(&mut data)?;
                brand = Some(data);
            }
            b"moov" if moov.is_none() => {
                if content > LARGEST_MOOV {
                    return Err(Error::damaged("its index is far too large"));
                }
                let mut data = vec![0; content as usize];
                file.read_exact(&mut data)?;
                moov = Some(Node::nodes(b"moov", parse_nodes(&data, 1)?));
            }
            b"moof" => fragments = true,
            _ => {}
        }
        position += size;
    }
    let moov = moov.ok_or(Error::NotAnAudiobook("the index is missing"))?;
    if fragments || moov.child(b"mvex").is_some() {
        return Err(Error::UnknownFormat("fragmented MP4".into()));
    }
    Ok(Layout { brand: brand.unwrap_or_default(), moov })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_boxes_survive() {
        let tree = Node::nodes(
            b"moov",
            vec![
                Node::data(b"mvhd", vec![1, 2, 3]),
                Node::nodes(b"udta", vec![Node::data(b"abcd", vec![9; 40]), Node::data(b"Xtra", vec![])]),
            ],
        );
        let bytes = tree.to_bytes();
        assert_eq!(bytes.len() as u64, tree.size());
        assert_eq!(parse_nodes(&bytes, 0).unwrap(), vec![tree]);
    }

    #[test]
    fn nonsense_is_refused() {
        // a box that claims to be larger than its surroundings
        assert!(parse_nodes(&[0, 0, 0, 99, b's', b't', b't', b's'], 0).is_err());
        // a box smaller than its own head
        assert!(parse_nodes(&[0, 0, 0, 3, b's', b't', b't', b's'], 0).is_err());
        // nested without end
        let mut deep = Vec::new();
        for level in (0..40u32).rev() {
            deep.extend((8 * (level + 1)).to_be_bytes());
            deep.extend(b"trak");
        }
        deep.reverse();
        assert!(parse_nodes(&deep, 0).is_err());
        assert!(matches!(
            read_layout(&mut std::io::Cursor::new(b"ID3\x04 something else".to_vec())),
            Err(Error::NotAnAudiobook(_))
        ));
        assert!(matches!(read_layout(&mut std::io::Cursor::new(Vec::new())), Err(Error::NotAnAudiobook(_))));
        // the download stopped in the middle
        let mut cut = Node::data(b"ftyp", b"M4B \0\0\0\0".to_vec()).to_bytes();
        cut.extend(5000u32.to_be_bytes());
        cut.extend(b"mdat and then nothing");
        assert!(matches!(read_layout(&mut std::io::Cursor::new(cut)), Err(Error::Damaged(_))));
    }
}
