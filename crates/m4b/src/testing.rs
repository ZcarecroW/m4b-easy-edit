//! Small audiobooks with a computer voice, made from nothing. For tests: here and in the app.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use fdk::{AacEncoder, Encoder, Packet, Profile};

use crate::book::Book;
use crate::chapters::Chapter;
use crate::error::Result;
use crate::mp4::Node;
use crate::mp4::build::{self, Table};
use crate::save::{Changes, save};
use crate::tags::{Cover, Details};
use crate::work::Control;

#[derive(Debug, Clone)]
pub struct Recipe {
    pub seconds: f32,
    /// How often the same is said: long books in no time.
    pub repeat: u32,
    pub sample_rate: u32,
    pub channels: u16,
    pub kbits: u32,
    pub chapters: Vec<Chapter>,
    pub details: Details,
    pub cover: bool,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            seconds: 12.0,
            repeat: 1,
            sample_rate: 44_100,
            channels: 2,
            kbits: 128,
            chapters: [(0, "Vorwort"), (4000, "Kapitel 1 – Größe"), (9000, "Epilog")]
                .map(|(start_ms, title)| Chapter { start_ms, title: title.into() })
                .to_vec(),
            details: Details {
                title: "Der Ärger mit den Büchern".into(),
                author: "Jörg Müller".into(),
                narrator: "Änne Groß".into(),
                year: "2024".into(),
                genre: "Audiobook".into(),
                ..Details::default()
            },
            cover: true,
        }
    }
}

pub fn control(cancel: &AtomicBool) -> Control<'_> {
    Control { threads: 4, on_thread: &|| {}, progress: &|_| {}, cancel }
}

/// Something like a voice: a buzzing tone of changing pitch, cut into syllables, with pauses and a little breath.
pub fn voice(seconds: f32, sample_rate: u32, channels: u16) -> Vec<f32> {
    let rate = sample_rate as f32;
    let mut phase = 0.0f32;
    let mut noise = 0x1234_5678u32;
    let mut low = 0.0f32;
    let count = (seconds * rate) as usize;
    let mut out = Vec::with_capacity(count * usize::from(channels));
    for i in 0..count {
        let t = i as f32 / rate;
        let pitch = 118.0 + 22.0 * (t * 1.7).sin() + 9.0 * (t * 5.1).sin();
        phase = (phase + pitch / rate).fract();
        // a pause after every sentence; sentences have different lengths
        let pause = if (t + 0.8 * (t * 0.31).sin()) % 3.7 > 3.1 { 0.0 } else { 1.0 };
        let syllable = (t * 4.3 * std::f32::consts::PI).sin().abs().powf(0.6);
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let breath = (noise >> 16) as f32 / 32768.0 - 1.0;
        let colour = (0.12 + 0.1 * (t * 3.0).sin()) * 44_100.0 / rate;
        low += colour.min(0.9) * ((1.0 - 2.0 * phase) - low);
        let sample = pause * syllable * (0.55 * low + 0.02 * breath);
        for channel in 0..channels {
            out.push(sample * (1.0 - 0.3 * f32::from(channel)));
        }
    }
    out
}

/// A small picture.
pub fn cover() -> Cover {
    Cover { mime: "image/png", data: include_bytes!("../testdata/cover.png").to_vec() }
}

/// Writes the audiobook and returns what is spoken in it.
pub fn make(path: &Path, recipe: &Recipe) -> Result<Vec<f32>> {
    let pcm = voice(recipe.seconds, recipe.sample_rate, recipe.channels);
    let plain = path.with_extension("plain");
    std::fs::write(&plain, plain_file(&pcm, recipe)?)?;
    let finished = {
        let book = Book::open(&plain)?;
        let changes = Changes {
            details: Some(recipe.details.clone()),
            cover: recipe.cover.then(|| Some(cover())),
            chapters: Some(recipe.chapters.clone()),
            sound: None,
        };
        let folder = path.parent().unwrap_or(Path::new("."));
        save(&book, &changes, folder, "test", &control(&AtomicBool::new(false)))?
    };
    finished.name(path, true)?;
    std::fs::remove_file(&plain)?;
    Ok(pcm)
}

/// AAC-LC in the simplest file possible: no chapters, no details, the index at the end.
fn plain_file(pcm: &[f32], recipe: &Recipe) -> Result<Vec<u8>> {
    let mut encoder = AacEncoder::new(Profile::Lc, recipe.sample_rate, recipe.channels, recipe.kbits * 1000)?;
    let mut packets: Vec<Packet> = Vec::new();
    encoder.encode(pcm, &mut packets)?;
    encoder.finish(&mut packets)?;
    let stream = encoder.stream();

    let mut file = Node::data(b"ftyp", b"M4A \0\0\0\0M4A mp42isom".to_vec()).to_bytes();
    let start = file.len() as u64 + 8;
    let times = recipe.repeat as usize;
    let sizes = packets.iter().map(|p| p.data.len() as u32).collect::<Vec<_>>().repeat(times);
    Node::data(b"mdat", packets.into_iter().flat_map(|p| p.data).collect::<Vec<_>>().repeat(times))
        .write(&mut file);

    let length = (pcm.len() / usize::from(recipe.channels) * times) as u64;
    let milliseconds = length * 1000 / u64::from(recipe.sample_rate);
    let mut mvhd =
        [0u32, 0, 1000, milliseconds as u32, 0x0001_0000, 0x0100_0000, 0, 0].map(u32::to_be_bytes).concat();
    let matrix = [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000].map(u32::to_be_bytes).concat();
    mvhd.extend(&matrix);
    mvhd.extend([0; 24]);
    mvhd.extend(2u32.to_be_bytes());
    let mut tkhd = [0u32, 0, 1, 0, milliseconds as u32, 0, 0, 0, 0x0100_0000].map(u32::to_be_bytes).concat();
    tkhd.extend(&matrix);
    tkhd.extend([0; 8]);
    let mut hdlr = vec![0; 4];
    hdlr.extend(b"soun");
    hdlr.extend([0; 12]);
    hdlr.extend(b"SoundHandler\0");
    let mut dref = 1u32.to_be_bytes().to_vec();
    dref.extend(Node::full(b"url ", 0, 1, &[]).to_bytes());

    let count = sizes.len() as u32;
    let durations = [(count, stream.frame)];
    let table = Table { durations: &durations, sizes: &sizes, per_chunk: count, sync: None };
    let mut stbl =
        vec![build::stsd_aac(&stream.config, stream.sample_rate, stream.channels, recipe.kbits * 1000, 2000)];
    stbl.extend(build::sample_table(&table, &[start], false));
    let minf = vec![
        Node::full(b"smhd", 0, 0, &[0; 4]),
        Node::data(b"dinf", Node::full(b"dref", 0, 0, &dref).to_bytes()),
        Node::nodes(b"stbl", stbl),
    ];
    let mdia = vec![
        build::mdhd(stream.sample_rate, u64::from(count) * u64::from(stream.frame), [0x15, 0xc7]),
        Node::full(b"hdlr", 0, 0, &hdlr),
        Node::nodes(b"minf", minf),
    ];
    let trak = vec![
        Node::full(b"tkhd", 0, 3, &tkhd),
        build::edts(milliseconds, u64::from(stream.delay)),
        Node::nodes(b"mdia", mdia),
    ];
    Node::nodes(b"moov", vec![Node::full(b"mvhd", 0, 0, &mvhd), Node::nodes(b"trak", trak)]).write(&mut file);
    Ok(file)
}
