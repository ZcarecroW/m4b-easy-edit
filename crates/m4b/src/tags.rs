//! Title, author, cover …: the `ilst` box, read and written by the `mp4ameta` library.
//!
//! The library gets a tiny MP4 file in memory that holds only the details. The book itself never passes through it: its
//! chapter code cannot count beyond 255 and would move the whole sound for every change.

use std::borrow::Cow;
use std::io::Cursor;

use mp4ameta::ident::FreeformIdentStatic;
use mp4ameta::{Data, Fourcc, FreeformIdent, Img, ImgFmt, MediaType, ReadConfig, Tag, WriteConfig};

use crate::chapters::plain;
use crate::error::{Error, Result};
use crate::mp4::node::{Body, readable_nodes};
use crate::mp4::{Node, read_layout};
use crate::sound::guarded;

/// What the app shows and changes. Empty means "not there". All other details stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub mime: &'static str,
    pub data: Vec<u8>,
}

const NARRATOR: Fourcc = Fourcc(*b"\xa9nrt");
const PUBLISHER: Fourcc = Fourcc(*b"\xa9pub");
const LONG_DESCRIPTION: Fourcc = Fourcc(*b"ldes");

const fn itunes(name: &'static str) -> FreeformIdentStatic {
    FreeformIdent::new_static("com.apple.iTunes", name)
}
const SERIES: FreeformIdentStatic = itunes("SERIES");
const SERIES_PART: FreeformIdentStatic = itunes("SERIES-PART");
const PUBLISHER_NAME: FreeformIdentStatic = itunes("PUBLISHER");
/// Written by iTunes about one certain encoding of the sound. Wrong as soon as the sound is a different one.
const ABOUT_THE_SOUND: [FreeformIdentStatic; 2] = [itunes("iTunSMPB"), itunes("iTunNORM")];

/// The details of a book, ready to be read, changed and written back.
pub struct Tags {
    tag: Tag,
    udta: Option<Node>,
    /// Some of what is in the file cannot be read.
    incomplete: bool,
    changed: bool,
}

impl Tags {
    pub fn read(moov: &Node) -> Result<Self> {
        moov.child(b"mvhd").ok_or_else(|| Error::damaged("its head is missing"))?;
        // only the details, not chapters and whatever else is in there
        let meta = moov.path(&[b"udta", b"meta"]).map(tidy);
        let lost = meta.as_ref().is_some_and(|(_, complete)| !complete);
        let udta = meta.map(|(meta, _)| Node::nodes(b"udta", vec![meta]));
        let config = ReadConfig { read_meta_items: true, read_image_data: true, ..ReadConfig::NONE };
        let file = small_file(udta.as_ref());
        // Details that cannot be read are no reason to refuse the book: then it has none.
        let tag = guarded(|| Tag::read_with(&mut Cursor::new(file), &config)).and_then(|tag| tag.ok());
        let incomplete = lost || (tag.is_none() && udta.is_some());
        Ok(Self { tag: tag.unwrap_or_default(), udta, incomplete, changed: false })
    }

    pub fn details(&self) -> Details {
        let tag = &self.tag;
        let text = |value: Option<&str>| value.unwrap_or_default().trim().to_owned();
        let code = |code: &Fourcc| tag.strings_of(code).next();
        let named = |name: &FreeformIdentStatic| tag.strings_of(name).next();
        Details {
            title: text(tag.title().or(tag.album())),
            author: text(tag.album_artist().or(tag.artist())),
            narrator: text(code(&NARRATOR).or(tag.composer())),
            series: text(named(&SERIES).or(tag.movement())),
            part: match named(&SERIES_PART) {
                Some(part) => text(Some(part)),
                None => tag.movement_index().map(|n| n.to_string()).unwrap_or_default(),
            },
            year: text(tag.year()),
            genre: text(tag.genre()),
            publisher: text(code(&PUBLISHER).or(named(&PUBLISHER_NAME)).or(tag.label())),
            description: text(code(&LONG_DESCRIPTION).or(tag.description()).or(tag.comment())),
        }
    }

    pub fn cover(&self) -> Option<Cover> {
        let image = self.tag.artwork()?;
        // The type in the file is often wrong, the first bytes are not.
        let mime = match image.data {
            [0xff, 0xd8, ..] => "image/jpeg",
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            _ => return None,
        };
        Some(Cover { mime, data: image.data.to_vec() })
    }

    /// Changes only what is different from before. Afterwards [`Tags::details`] says the same as `new`: an emptied field
    /// takes the ones along that would be shown in its place.
    pub fn set_details(&mut self, new: &Details) {
        let old = self.details();
        self.changed |= *new != old;
        let tag = &mut self.tag;
        let same = |field: Option<&str>, old: &str| field.is_none_or(|f| f.trim() == old);
        if new.title != old.title {
            if same(tag.album(), &old.title) || new.title.trim().is_empty() {
                put(&new.title, tag, Tag::remove_album_of, |t, v| t.set_album(v));
            }
            put(&new.title, tag, |t| t.remove_title(), |t, v| t.set_title(v));
        }
        if new.author != old.author {
            // "Author, Narrator" in the artist field is somebody's choice and stays
            if same(tag.artist(), &old.author) || new.author.trim().is_empty() {
                put(&new.author, tag, |t| t.remove_artists(), |t, v| t.set_artist(v));
            }
            put(&new.author, tag, |t| t.remove_album_artists(), |t, v| t.set_album_artist(v));
        }
        if new.narrator != old.narrator {
            put(
                &new.narrator,
                tag,
                |t| t.remove_data_of(&NARRATOR),
                |t, v| t.set_data(NARRATOR, Data::Utf8(v)),
            );
            put(&new.narrator, tag, |t| t.remove_composers(), |t, v| t.set_composer(v));
        }
        if new.series != old.series {
            put(&new.series, tag, |t| t.remove_data_of(&SERIES), |t, v| t.set_data(SERIES, Data::Utf8(v)));
            put(&new.series, tag, |t| t.remove_movement(), |t, v| t.set_movement(v));
        }
        if new.part != old.part {
            put(
                &new.part,
                tag,
                |t| t.remove_data_of(&SERIES_PART),
                |t, v| t.set_data(SERIES_PART, Data::Utf8(v)),
            );
            match new.part.trim().parse() {
                Ok(number) => tag.set_movement_index(number),
                Err(_) => tag.remove_movement_index(),
            }
        }
        if new.year != old.year {
            put(&new.year, tag, |t| t.remove_year(), |t, v| t.set_year(v));
        }
        if new.genre != old.genre {
            tag.remove_genres();
            put(&new.genre, tag, |_| {}, |t, v| t.set_custom_genre(v));
        }
        if new.publisher != old.publisher {
            put(
                &new.publisher,
                tag,
                |t| t.remove_data_of(&PUBLISHER),
                |t, v| t.set_data(PUBLISHER, Data::Utf8(v)),
            );
            put(
                &new.publisher,
                tag,
                |t| t.remove_data_of(&PUBLISHER_NAME),
                |t, v| t.set_data(PUBLISHER_NAME, Data::Utf8(v)),
            );
            if new.publisher.trim().is_empty() {
                tag.remove_label();
            }
        }
        if new.description != old.description {
            put(&new.description, tag, |t| t.remove_descriptions(), |t, v| t.set_description(v));
            let long = |t: &mut Tag, v| t.set_data(LONG_DESCRIPTION, Data::Utf8(v));
            put(&new.description, tag, |t| t.remove_data_of(&LONG_DESCRIPTION), long);
            if new.description.trim().is_empty() {
                tag.remove_comments();
            }
        }
    }

    pub fn set_cover(&mut self, cover: Option<Cover>) {
        self.changed = true;
        self.tag.remove_artworks();
        if let Some(cover) = cover {
            let format = if cover.mime == "image/png" { ImgFmt::Png } else { ImgFmt::Jpeg };
            self.tag.set_artwork(Img::new(format, cover.data));
        }
    }

    /// The sound was made anew: by whom, and old remarks about it go.
    pub fn set_encoder(&mut self, name: &str) {
        for ident in &ABOUT_THE_SOUND {
            self.tag.remove_data_of(ident);
        }
        self.tag.set_encoder(name);
    }

    /// Puts the details into the file's own index.
    pub fn write(&mut self, moov: &mut Node) -> Result<()> {
        // What nobody here understands stays as it is, unless the user wants other details.
        if self.incomplete && !self.changed {
            return Ok(());
        }
        // Players sort by it: "this is an audiobook, remember where I was".
        self.tag.set_media_type(MediaType::AudioBook);
        let mut file = Cursor::new(small_file(self.udta.as_ref()));
        let config = WriteConfig { write_meta_items: true, ..WriteConfig::NONE };
        guarded(|| self.tag.write_with(&mut file, &config))
            .ok_or_else(|| Error::Tags("the library failed".into()))?
            .map_err(|e| Error::Tags(e.to_string()))?;
        let written = read_layout(&mut file)?.moov;
        let meta = written
            .path(&[b"udta", b"meta"])
            .cloned()
            .ok_or_else(|| Error::Tags("nothing written".into()))?;
        if moov.child(b"udta").is_none_or(|n| matches!(n.body, Body::Data(_))) {
            moov.put(Node::nodes(b"udta", Vec::new()));
        }
        if let Some(udta) = moov.child_mut(b"udta") {
            udta.put(meta);
        }
        Ok(())
    }
}

/// The `meta` box without what makes the library give up on everything: one title that was cut in the middle of a letter,
/// and all details and the cover would be gone. Here only the broken value itself is repaired or left out. `false`: something
/// was left out.
fn tidy(meta: &Node) -> (Node, bool) {
    let data = meta.bytes();
    // QuickTime leaves out version and flags
    let boxes = if data.get(4..8) == Some(b"hdlr") { data } else { data.get(4..).unwrap_or_default() };
    let mut out = vec![0; 4];
    let (nodes, rest) = readable_nodes(boxes, 0);
    let mut complete = is_padding(rest);
    for node in nodes {
        if node.kind == *b"ilst" {
            let (items, rest) = readable_nodes(node.bytes(), 0);
            complete &= is_padding(rest);
            let mut list = Vec::new();
            for item in &items {
                let (tidied, whole) = tidy_item(item);
                list.extend(tidied);
                complete &= whole;
            }
            Node::nodes(b"ilst", list).write(&mut out);
        } else {
            node.write(&mut out);
        }
    }
    (Node::data(b"meta", out), complete)
}

fn is_padding(data: &[u8]) -> bool {
    data.iter().all(|b| *b == 0)
}

fn tidy_item(item: &Node) -> (Option<Node>, bool) {
    // A size of 0 means "up to the end": zeros used as padding, but something may stand behind them.
    if item.kind == [0; 4] || item.kind == *b"free" {
        return (None, item.kind == *b"free" || is_padding(item.bytes()));
    }
    let mut parts = Vec::new();
    let (nodes, rest) = readable_nodes(item.bytes(), 0);
    let mut complete = is_padding(rest);
    for part in nodes {
        let tidied = match &part.kind {
            b"data" => tidy_value(part.bytes()).map(|value| Node::data(b"data", value)),
            b"mean" | b"name" => part
                .bytes()
                .get(4..)
                .map(|text| Node::full(&part.kind, 0, 0, String::from_utf8_lossy(text).as_bytes())),
            _ => None,
        };
        complete &= tidied.is_some();
        parts.extend(tidied);
    }
    if parts.iter().any(|p| p.kind == *b"data") {
        (Some(Node::nodes(&item.kind, parts)), complete)
    } else {
        (None, false)
    }
}

/// Version, type and language, then the value.
fn tidy_value(data: &[u8]) -> Option<Vec<u8>> {
    const TEXT: u32 = 1;
    const WIDE_TEXT: u32 = 2;
    const JPEG: u32 = 13;
    const PNG: u32 = 14;
    let (head, value) = data.split_at_checked(8)?;
    let (kind, value) = match u32::from_be_bytes([0, head[1], head[2], head[3]]) {
        TEXT => match std::str::from_utf8(value) {
            Ok(_) => (TEXT, Cow::Borrowed(value)),
            // a picture that says it is text
            Err(_) if value.starts_with(&[0xff, 0xd8]) => (JPEG, Cow::Borrowed(value)),
            Err(_) if value.starts_with(b"\x89PNG") => (PNG, Cow::Borrowed(value)),
            // cut off in the middle of a letter
            Err(e) if e.error_len().is_none() => (TEXT, Cow::Borrowed(&value[..e.valid_up_to()])),
            Err(_) => (TEXT, Cow::Owned(plain(value).into_bytes())),
        },
        WIDE_TEXT => {
            let units: Vec<u16> = value.as_chunks().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
            match String::from_utf16(&units) {
                Ok(_) if value.len().is_multiple_of(2) => (WIDE_TEXT, Cow::Borrowed(value)),
                _ => (TEXT, Cow::Owned(String::from_utf16_lossy(&units).into_bytes())),
            }
        }
        other => (other, Cow::Borrowed(value)),
    };
    Some([&kind.to_be_bytes()[..], &[0; 4], &value].concat())
}

/// Sets the value, or removes the field when there is none.
fn put(value: &str, tag: &mut Tag, remove: impl FnOnce(&mut Tag), set: impl FnOnce(&mut Tag, String)) {
    let value = value.trim();
    if value.is_empty() { remove(tag) } else { set(tag, value.to_owned()) }
}

trait RemoveAlbum {
    fn remove_album_of(&mut self);
}
impl RemoveAlbum for Tag {
    fn remove_album_of(&mut self) {
        self.remove_album();
    }
}

/// A file with nothing but the details, for the library. Its head is not that of the book: the library calculates with the
/// numbers in there, whatever they are.
fn small_file(udta: Option<&Node>) -> Vec<u8> {
    let mut head = [0u32, 0, 1000, 0, 0x0001_0000, 0x0100_0000, 0, 0].map(u32::to_be_bytes).concat();
    head.extend([0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000].map(u32::to_be_bytes).concat());
    head.extend([0; 24]);
    head.extend(2u32.to_be_bytes());
    let mvhd = Node::full(b"mvhd", 0, 0, &head);
    let mut file = Node::data(b"ftyp", b"M4A \0\0\0\0M4A isom".to_vec()).to_bytes();
    let boxes = std::iter::once(mvhd).chain(udta.cloned()).collect();
    Node::nodes(b"moov", boxes).write(&mut file);
    Node::data(b"mdat", Vec::new()).write(&mut file);
    file
}
