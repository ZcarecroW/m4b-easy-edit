//! Files that are not damaged, only different: how other programs write them, and what people do with them.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use m4b::book::Unusable;
use m4b::mp4::{Node, read_layout};
use m4b::save::{Changes, save};
use m4b::testing::{Recipe, control, cover, make};
use m4b::{Book, Details};

/// A small book whose index is changed by `change`. The sound stays where it is, the new index stands at the end.
fn strange(path: &Path, change: impl FnOnce(&mut Node)) {
    make(path, &Recipe { seconds: 6.0, ..Recipe::default() }).unwrap();
    let mut file = std::fs::read(path).unwrap();
    let mut moov = read_layout(&mut std::io::Cursor::new(&file)).unwrap().moov;
    let at = file.windows(4).position(|w| w == b"moov").unwrap();
    file[at..at + 4].copy_from_slice(b"free");
    change(&mut moov);
    moov.write(&mut file);
    std::fs::write(path, file).unwrap();
}

fn saved(book: &Book, changes: &Changes, name: &str) -> Book {
    let path = book.path.with_file_name(name);
    let finished = save(book, changes, path.parent().unwrap(), "test", &control(&AtomicBool::new(false)));
    finished.unwrap().name(&path, false).unwrap();
    Book::open(&path).unwrap()
}

/// `kind` with one value, as it stands in the list of details.
fn item(kind: &[u8; 4], value_type: u8, value: &[u8]) -> Vec<u8> {
    let data = [&[0, 0, 0, value_type, 0, 0, 0, 0], value].concat();
    Node::data(kind, Node::data(b"data", data).to_bytes()).to_bytes()
}

/// Adds bytes to the end of the list of details.
fn add_to_list(moov: &mut Node, more: &[u8]) {
    let meta = moov.path_mut(&[b"udta", b"meta"]).unwrap();
    let mut data = meta.bytes().to_vec();
    let at = data.windows(4).position(|w| w == b"ilst").unwrap() - 4;
    let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    data.splice(at + size..at + size, more.iter().copied());
    data[at..at + 4].copy_from_slice(&((size + more.len()) as u32).to_be_bytes());
    *meta = Node::data(b"meta", data);
}

#[test]
fn one_broken_detail_does_not_take_the_others_along() {
    let folder = tempfile::tempdir().unwrap();
    let wanted = Recipe::default().details;
    let cases: [(&str, Vec<u8>, &str); 6] = [
        ("cut inside of a letter", item(b"desc", 1, b"Gr\xc3"), "Gr"),
        ("one byte per letter", item(b"desc", 1, b"Gr\xfc\xdfe"), "Grüße"),
        ("half a letter in UTF-16", item(b"desc", 2, b"\0G\0r\xd8\0"), "Gr\u{fffd}"),
        (
            "another version",
            [&item(b"desc", 1, b"Gut")[..16], b"\x07", &item(b"desc", 1, b"Gut")[17..]].concat(),
            "Gut",
        ),
        ("a picture called text", item(b"covr", 1, b"\xff\xd8\xff"), ""),
        ("zeros behind the list", vec![0; 40], ""),
    ];
    for (name, bytes, description) in cases {
        let path = folder.path().join(format!("{name}.m4b"));
        strange(&path, |moov| add_to_list(moov, &bytes));
        let book = Book::open(&path).unwrap();
        let expected = Details { description: description.into(), ..wanted.clone() };
        assert_eq!((&book.details, book.cover()), (&expected, Some(cover())), "{name}");
        let new = saved(&book, &Changes::default(), &format!("{name} new.m4b"));
        assert_eq!((&new.details, new.cover()), (&expected, Some(cover())), "{name}");
    }
}

#[test]
fn details_nobody_can_read_stay_in_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let meta = |path: &Path| {
        let moov = read_layout(&mut std::fs::File::open(path).unwrap()).unwrap().moov;
        moov.path(&[b"udta", b"meta"]).unwrap().bytes().to_vec()
    };
    let behind = item(b"desc", 1, b"still there");
    let wrong_size = [&[0xff, 0xff, 0xff, 0xf0][..], b"\xa9cmt", &[1; 20], &behind].concat();
    let zeros_between = [&[0; 16][..], &behind].concat();
    for (name, bytes) in [("size", wrong_size), ("zeros", zeros_between)] {
        let path = folder.path().join(format!("{name}.m4b"));
        strange(&path, |moov| add_to_list(moov, &bytes));
        let book = Book::open(&path).unwrap();
        assert_eq!((&book.details, book.cover()), (&Recipe::default().details, Some(cover())), "{name}");
        let new = saved(&book, &Changes::default(), &format!("{name} new.m4b"));
        assert_eq!(meta(&new.path), meta(&path), "{name}");
        // whoever changes something gets a list everybody can read
        let details = Details { title: "Neu".into(), ..book.details.clone() };
        let changes = Changes { details: Some(details.clone()), ..Changes::default() };
        let new = saved(&book, &changes, &format!("{name} changed.m4b"));
        assert_eq!((new.details.clone(), new.cover()), (details, Some(cover())), "{name}");
    }
}

#[test]
fn whatever_a_track_has_to_say_about_itself_stays() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("book.m4b");
    let private =
        [&Node::data(b"name", b"Voice".to_vec()).to_bytes()[..], b"\xff\xff\xff\xf0private"].concat();
    let is_there = |path: &Path| {
        let file = std::fs::read(path).unwrap();
        file.windows(private.len()).any(|w| w == private)
    };
    strange(&path, |moov| {
        let trak = moov.children_mut().iter_mut().rfind(|n| n.kind == *b"trak").unwrap();
        trak.put(Node::data(b"udta", private.clone()));
    });
    assert!(is_there(&path));
    assert!(is_there(&saved(&Book::open(&path).unwrap(), &Changes::default(), "new.m4b").path));
}

#[test]
fn details_in_front_of_nonsense_are_read_and_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("book.m4b");
    strange(&path, |moov| {
        let mut udta: Vec<u8> = Vec::new();
        moov.child(b"udta").unwrap().children().iter().for_each(|n| n.write(&mut udta));
        udta.extend(b"\xff\xff\xff\xf0junk");
        *moov.child_mut(b"udta").unwrap() = Node::data(b"udta", udta);
    });
    let book = Book::open(&path).unwrap();
    assert_eq!((&book.details, book.cover()), (&Recipe::default().details, Some(cover())));
    let new = saved(&book, &Changes::default(), "new.m4b");
    assert_eq!((&new.details, new.cover()), (&book.details, book.cover()));
}

#[test]
fn an_empty_field_is_empty_afterwards() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("book.m4b");
    let label = [
        Node::full(b"mean", 0, 0, b"com.apple.iTunes"),
        Node::full(b"name", 0, 0, b"LABEL"),
        Node::full(b"data", 0, 1, b"\0\0\0\0Label"),
    ];
    let label = Node::nodes(b"----", label.to_vec()).to_bytes();
    // Fields that are shown when title, author … are missing, each with another text
    let more = [
        item(b"\xa9alb", 1, b"The Book"),
        item(b"\xa9ART", 1, b"Author, Narrator"),
        label,
        item(b"\xa9cmt", 1, b"Comment"),
        item(b"desc", 1, b"Description"),
    ];
    strange(&path, |moov| {
        let meta = moov.path_mut(&[b"udta", b"meta"]).unwrap();
        let data = meta.bytes().to_vec();
        // not twice: the names of the ones that are there become unknown ones
        let data = [b"\xa9alb", b"\xa9ART"].iter().fold(data, |mut data, kind| {
            if let Some(at) = data.windows(4).position(|w| w == *kind) {
                data[at..at + 4].copy_from_slice(b"xxxx");
            }
            data
        });
        *meta = Node::data(b"meta", data);
        add_to_list(moov, &more.concat());
    });
    let book = Book::open(&path).unwrap();
    assert_eq!(
        (book.details.publisher.as_str(), book.details.description.as_str()),
        ("Label", "Description")
    );
    for (n, details) in [
        Details { title: String::new(), ..book.details.clone() },
        Details { author: "  ".into(), ..book.details.clone() },
        Details { publisher: String::new(), description: String::new(), ..book.details.clone() },
        Details::default(),
    ]
    .into_iter()
    .enumerate()
    {
        let new = saved(
            &book,
            &Changes { details: Some(details.clone()), ..Changes::default() },
            &format!("{n}.m4b"),
        );
        assert_eq!(new.details, Details { author: details.author.trim().into(), ..details });
    }
}

/// The numbers of the descriptions, sample by sample.
fn descriptions(moov: &Node) -> Vec<u32> {
    let sound = moov.children().iter().filter(|n| n.kind == *b"trak");
    let stbl = sound
        .filter_map(|t| t.path(&[b"mdia", b"minf", b"stbl"]))
        .find(|s| s.child(b"stsd").unwrap().bytes()[12..16] == *b"mp4a")
        .unwrap();
    let numbers = |kind: &[u8; 4]| -> Vec<u32> {
        let table = &stbl.child(kind).unwrap().bytes()[4..];
        table.as_chunks().0.iter().map(|b| u32::from_be_bytes(*b)).collect()
    };
    let (runs, chunks) = (numbers(b"stsc"), numbers(b"stco")[0]);
    let runs: &[[u32; 3]] = runs[1..].as_chunks().0;
    let mut all = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        let until = runs.get(i + 1).map_or(chunks + 1, |next| next[0]);
        all.extend(vec![run[2]; ((until - run[0]) * run[1]) as usize]);
    }
    all
}

#[test]
fn joined_books_keep_the_description_of_every_part() {
    let folder = tempfile::tempdir().unwrap();
    // The same description twice is only a formality. With two different ones a decoder has to start anew in the middle.
    for different in [false, true] {
        let path = folder.path().join(format!("{different}.m4b"));
        strange(&path, |moov| {
            let traks = moov.children_mut().iter_mut().filter(|n| n.kind == *b"trak");
            let stbl = traks
                .filter_map(|t| t.path_mut(&[b"mdia", b"minf", b"stbl"]))
                .find(|s| s.child(b"stsd").unwrap().bytes()[12..16] == *b"mp4a")
                .unwrap();
            let old = stbl.child(b"stsd").unwrap().bytes().to_vec();
            let mut second = old[8..].to_vec();
            if different {
                // AudioSpecificConfig: another sample rate
                let at = second.windows(5).position(|w| w[0] == 5 && w[1..4] == [0x80; 3]).unwrap() + 5;
                second[at + 1] ^= 0x80;
            }
            let mut stsd = old.clone();
            stsd[4..8].copy_from_slice(&2u32.to_be_bytes());
            stsd.extend(second);
            stbl.put(Node::data(b"stsd", stsd));
            // from the third chunk on the second one
            let stsc = stbl.child(b"stsc").unwrap().bytes().to_vec();
            let first: [u8; 12] = stsc[8..20].try_into().unwrap();
            let per_chunk = &first[4..8];
            let last = &stsc[20..];
            let count = 2 + last.len() as u32 / 12;
            let run = |chunk: u32, per_chunk: &[u8], d: u32| {
                [&chunk.to_be_bytes()[..], per_chunk, &d.to_be_bytes()].concat()
            };
            let mut new = [&[0; 4][..], &count.to_be_bytes(), &first, &run(3, per_chunk, 2)].concat();
            last.as_chunks::<12>().0.iter().for_each(|r| new.extend([&r[..8], &2u32.to_be_bytes()].concat()));
            stbl.put(Node::data(b"stsc", new));
        });
        let layout = |path: &Path| read_layout(&mut std::fs::File::open(path).unwrap()).unwrap().moov;
        let before = descriptions(&layout(&path));
        assert!(before.contains(&1) && before.contains(&2));
        let book = Book::open(&path).unwrap();
        assert_eq!(matches!(book.sound, Err(Unusable::Unknown(_))), different, "{:?}", book.sound);
        let details = Some(Details { title: "Neu".into(), ..book.details.clone() });
        let new = saved(&book, &Changes { details, ..Changes::default() }, &format!("{different} new.m4b"));
        assert_eq!(descriptions(&layout(&new.path)), before);
        assert_eq!(new.sound, book.sound);
    }
}

#[test]
fn a_small_file_does_not_become_a_huge_one() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("book.m4b");
    let table = |values: &[u32]| values.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    strange(&path, |moov| {
        // one more track: 50 million samples of one byte, in 500 chunks that all lie at the same place
        let mut trak = moov.children().iter().rfind(|n| n.kind == *b"trak").unwrap().clone();
        trak.remove(&[b"tref"]);
        let stbl = trak.path_mut(&[b"mdia", b"minf", b"stbl"]).unwrap();
        stbl.remove(&[b"co64", b"stz2"]);
        stbl.put(Node::data(b"stsz", table(&[0, 1, 50_000_000])));
        stbl.put(Node::data(b"stsc", table(&[0, 1, 1, 100_000, 1])));
        stbl.put(Node::data(b"stco", table(&[&[0, 500][..], &[48; 500]].concat())));
        let hdlr = trak.path_mut(&[b"mdia", b"hdlr"]).unwrap();
        let mut data = hdlr.bytes().to_vec();
        data[8..12].copy_from_slice(b"vide");
        *hdlr = Node::data(b"hdlr", data);
        moov.children_mut().push(trak);
    });
    let book = Book::open(&path).unwrap();
    let new = saved(&book, &Changes::default(), "new.m4b");
    assert!(new.file_size < book.file_size * 2, "{} -> {}", book.file_size, new.file_size);
}

/// Folders for author, series and title: more than 260 characters are nothing special.
#[test]
fn long_paths() {
    let folder = tempfile::tempdir().unwrap();
    for depth in [170, 200, 240, 300] {
        let mut deep = folder.path().join(depth.to_string());
        while deep.as_os_str().len() < depth {
            deep.push("Eine sehr lange Serie");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let path = deep.join("Ein Buch mit einem ziemlich langen Titel.m4b");
        std::fs::copy(source(folder.path()), &path).unwrap();
        let book = Book::open(&path).unwrap();
        let new =
            saved(&book, &Changes::default(), "Ein Buch mit einem ziemlich langen Titel (HE-AAC 48).m4b");
        assert_eq!(new.details, book.details);
    }
}

fn source(folder: &Path) -> std::path::PathBuf {
    let path = folder.join("source.m4b");
    if !path.exists() {
        make(&path, &Recipe { seconds: 2.0, ..Recipe::default() }).unwrap();
    }
    path
}
