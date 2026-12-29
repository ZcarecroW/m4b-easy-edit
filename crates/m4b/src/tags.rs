//! Title, author, cover …: the `ilst` box, read and written by the `mp4ameta` library.
//!
//! The library gets a tiny MP4 file in memory that holds only the details. The book itself never passes through it: its
//! chapter code cannot count beyond 255 and would move the whole sound for every change.

use std::io::Cursor;

use mp4ameta::ident::FreeformIdentStatic;
use mp4ameta::{Data, Fourcc, FreeformIdent, Img, ImgFmt, MediaType, ReadConfig, Tag, WriteConfig};

use crate::error::{Error, Result};
use crate::mp4::node::Body;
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
}

impl Tags {
    pub fn read(moov: &Node) -> Result<Self> {
        moov.child(b"mvhd").ok_or_else(|| Error::damaged("its head is missing"))?;
        let udta = moov.child(b"udta").filter(|n| matches!(n.body, Body::Nodes(_))).map(|udta| {
            // only the details, not chapters and whatever else is in there
            Node::nodes(b"udta", udta.children().iter().filter(|n| n.kind == *b"meta").cloned().collect())
        });
        let config = ReadConfig { read_meta_items: true, read_image_data: true, ..ReadConfig::NONE };
        let file = small_file(udta.as_ref());
        // Details that cannot be read are no reason to refuse the book: then it has none.
        let tag = guarded(|| Tag::read_with(&mut Cursor::new(file), &config));
        Ok(Self { tag: tag.and_then(|tag| tag.ok()).unwrap_or_default(), udta })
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

    /// Changes only what is different from before.
    pub fn set_details(&mut self, new: &Details) {
        let old = self.details();
        let tag = &mut self.tag;
        let same = |field: Option<&str>, old: &str| field.is_none_or(|f| f.trim() == old);
        if new.title != old.title {
            if same(tag.album(), &old.title) {
                put(&new.title, tag, Tag::remove_album_of, |t, v| t.set_album(v));
            }
            put(&new.title, tag, |t| t.remove_title(), |t, v| t.set_title(v));
        }
        if new.author != old.author {
            // "Author, Narrator" in the artist field is somebody's choice and stays
            if same(tag.artist(), &old.author) {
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
        }
        if new.description != old.description {
            put(&new.description, tag, |t| t.remove_descriptions(), |t, v| t.set_description(v));
            let long = |t: &mut Tag, v| t.set_data(LONG_DESCRIPTION, Data::Utf8(v));
            put(&new.description, tag, |t| t.remove_data_of(&LONG_DESCRIPTION), long);
        }
    }

    pub fn set_cover(&mut self, cover: Option<Cover>) {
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
