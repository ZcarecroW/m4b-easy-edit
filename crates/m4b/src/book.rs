//! An opened audiobook. Only its index is in memory, the sound stays in the file.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::chapters::{self, Chapter};
use crate::convert::Source;
use crate::error::{Error, Result};
use crate::mp4::track::read_codec;
use crate::mp4::{Codec, Node, Reader, Track, read_layout};
use crate::sound::{Sound, examine};
use crate::tags::{Cover, Details, Tags};

/// Why the sound of a book cannot be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unusable {
    /// A format nothing here can decode.
    Unknown(String),
    Protected(String),
    Damaged(String),
}

#[derive(Debug, Clone)]
pub struct Book {
    pub path: PathBuf,
    pub file_size: u64,
    pub codec: Codec,
    /// Without sound that can be read, details and chapters can still be edited.
    pub sound: std::result::Result<Sound, Unusable>,
    pub chapters: Vec<Chapter>,
    pub details: Details,
    pub duration_ms: u64,
    pub(crate) brand: Vec<u8>,
    pub(crate) moov: Node,
    pub(crate) movie_timescale: u32,
    /// Those that can be read; the others cannot be moved to a new file.
    pub(crate) tracks: Vec<Track>,
    /// Position in `tracks`.
    pub(crate) audio: usize,
    modified: Option<SystemTime>,
}

impl Book {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let about = file.metadata()?;
        if !about.is_file() {
            return Err(Error::NotAnAudiobook("a folder"));
        }
        let layout = read_layout(&mut file)?;
        let moov = layout.moov;
        let mut mvhd =
            Reader(moov.child(b"mvhd").ok_or_else(|| Error::damaged("its head is missing"))?.bytes());
        let version = mvhd.version()?;
        mvhd.take(if version == 0 { 8 } else { 16 })?;
        let movie_timescale = mvhd.u32()?.max(1);

        let traks = moov.children().iter().enumerate().filter(|(_, n)| n.kind == *b"trak");
        let read = traks.map(|(index, trak)| Track::read(trak, index, movie_timescale, about.len()));
        let (tracks, errors): (Vec<_>, Vec<_>) = read.partition(Result::is_ok);
        let tracks: Vec<Track> = tracks.into_iter().flatten().collect();
        // Tracks may share some data, but a small file must not become a huge one when it is saved.
        if tracks.iter().map(Track::bytes).sum::<u64>() / 2 > about.len() {
            return Err(Error::damaged("the index claims more than the file has"));
        }
        let sounds = || tracks.iter().enumerate().filter(|(_, t)| t.handler == *b"soun" && t.count() > 0);
        let Some((audio, track)) = sounds().find(|(_, t)| t.enabled).or_else(|| sounds().next()) else {
            // a damaged sound track is worse news than "no sound"
            return Err(errors
                .into_iter()
                .find_map(Result::err)
                .unwrap_or(Error::NotAnAudiobook("it has no sound")));
        };

        let codec = read_codec(&moov.children()[track.index], track)?;
        let sound = match examine(&mut file, &codec, track) {
            Ok(sound) => Ok(sound),
            Err(Error::UnknownFormat(name)) => Err(Unusable::Unknown(name)),
            Err(Error::Protected(name)) => Err(Unusable::Protected(name)),
            Err(Error::Damaged(what)) => Err(Unusable::Damaged(what)),
            Err(e) => return Err(e),
        };
        let duration_ms = match &sound {
            Ok(sound) => (sound.seconds() * 1000.0).round() as u64,
            Err(_) => {
                let length = track.length.unwrap_or_else(|| track.duration());
                (length as f64 * 1000.0 / f64::from(track.timescale)) as u64
            }
        };
        // Broken chapters are no reason to refuse the book.
        let chapters = chapters::read(&mut file, &moov, &tracks, track).unwrap_or_default();
        let details = Tags::read(&moov)?.details();
        Ok(Self {
            path: path.to_owned(),
            file_size: about.len(),
            codec,
            sound,
            chapters: chapters::tidy(chapters, duration_ms),
            details,
            duration_ms,
            brand: layout.brand,
            moov,
            movie_timescale,
            tracks,
            audio,
            modified: about.modified().ok(),
        })
    }

    pub fn cover(&self) -> Option<Cover> {
        Tags::read(&self.moov).ok()?.cover()
    }

    /// The recording, for reading and converting it.
    pub fn source(&self) -> Result<Source<'_>> {
        match &self.sound {
            Ok(sound) => Ok(Source { path: &self.path, codec: &self.codec, track: self.audio(), sound }),
            Err(Unusable::Unknown(name)) => Err(Error::UnknownFormat(name.clone())),
            Err(Unusable::Protected(name)) => Err(Error::Protected(name.clone())),
            Err(Unusable::Damaged(what)) => Err(Error::Damaged(what.clone())),
        }
    }

    pub(crate) fn audio(&self) -> &Track {
        &self.tracks[self.audio]
    }

    /// Bytes of the sound in the file.
    pub fn sound_bytes(&self) -> u64 {
        self.audio().bytes()
    }

    /// Average bitrate of the sound.
    pub fn kbits(&self) -> u32 {
        let bits = self.sound_bytes() * 8;
        (bits as f64 / self.duration_ms.max(1) as f64).round() as u32
    }

    /// Between opening and saving hours may pass. The index in memory must still fit the file.
    pub fn check_unchanged(&self) -> Result<()> {
        let now = std::fs::metadata(&self.path)?;
        let same = now.len() == self.file_size && now.modified().ok() == self.modified;
        if same { Ok(()) } else { Err(Error::Changed) }
    }
}
