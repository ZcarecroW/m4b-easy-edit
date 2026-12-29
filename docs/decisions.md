# Decisions

What was decided, and why. Whoever wants to change one of them should know what it was good for.

## 1. Only Windows and Linux, and only audiobooks

Owner's decision. No macOS build, no editor for all kinds of media: a small program that does one thing.

## 2. Three formats to write: HE-AAC, AAC-LC, xHE-AAC

These are the ones that make sense inside of an M4B for spoken words. HE-AAC v2 is used by itself for stereo up to 32 kbit/s. Left out: ALAC and FLAC (larger
than any original), Opus and MP3 (hardly a player takes them in an M4B). Reading is more generous: ALAC, FLAC and MP3 can be converted, too.

## 3. Fraunhofer's codecs, and no FFmpeg

FFmpeg would have been the obvious choice, but it does not contain what this app is about. Its own encoder writes only AAC-LC; HE-AAC needs `libfdk_aac`, which
ready-made builds leave out for licence reasons; and it reads xHE-AAC only in part (FFmpeg 8.0: mono from 40 kbit/s on). fdk-aac 3.0.0 has encoders for all three
formats and a new decoder in Rust, costs 3 MB instead of 100, and runs inside of the program, so parts of a book can be encoded at the same time.

The price: Fraunhofer's licence is no OSI licence. It allows free use and passing on if its text and the source code come along (hence `vendor/`), but it **grants
no patents**. Many patents on the older formats have run out by now, but nobody here has checked which ones still count:
that is up to whoever wants to sell something with this code.

## 4. Own code for the MP4 container

No library rewrites an M4B without losing something: they drop boxes they do not know, count chapters in a byte (255), cut titles in the middle of a letter, or
ignore the edit list and shift the sound. So `crates/m4b/src/mp4` keeps the file as a tree of boxes and changes only what has to change. Everything unknown
survives byte by byte. Only the list of details (`ilst`) goes through a library (`mp4ameta`).

Chapters are written twice, as every serious program does: as a text track (Apple) and as a `chpl` box (Nero, most Android players).

## 5. A book is encoded in parts, and nobody can hear it

Parts of about 45 seconds are cut in pauses and encoded at the same time. Every encoder starts a little before its part and throws that run-up away. The tests
compare such a file with one made in a single run (`tests/joints.rs`).

## 6. The original is never lost

- A new book is written completely to a hidden file, opened again, checked, and only then gets its name.
- Replacing: the original is renamed, the new file takes its place, then the original goes to the recycle bin. Where there is none (network drives), it stays under
  its new name and the app says so. If any step fails, everything is as before.
- Whether a chosen file is the original is asked of the system (number of the file), not of the name: other capital letters or a link are enough to fool a
  comparison of names. A link stays a link, the file it leads to is replaced.
- On Linux the new book gets the rights and the group of the original, so that a media server can still read it. If the group cannot be set, the new one gets
  no more than everybody.
- If a part of the original is damaged, the new file is silent there, the app says so, and the original is not replaced.

## 7. The sound stays as it is until a format is chosen

Whoever only wants to correct a title must not get a converted book. So "leave as it is" is always the first choice, and details and chapters are changed without
touching a single packet of sound.

Settings that a book cannot have (they may come from the last book, or are given to all books at once) become what comes closest. The app shows what that is.

## 8. Usual volume means −18 LUFS

Measured over the whole book by EBU R 128 with the `ebur128` library; peaks are caught by a limiter that looks ahead. −18 LUFS is common for audiobooks and
still leaves room for loud voices.

## 9. Updates

The user decides when the app looks for updates and whether it may install them by itself. That runs in Rust, because the interface is asleep while the window
is minimized. Updates are signed with a key that exists only on the owner's PC: not even somebody who takes over the GitHub account can send one
(`scripts/release-sign.mjs`, which signs only what GitHub has built from the commit the tag has on that PC). An update that may install itself does so when the app is closed, never in the middle of work. "Install and restart" waits for a book that
is being saved, too, and asks before unsaved changes are lost.

## 10. Nothing is taken over

The installer adds "Open with" and an entry in the context menu of M4B files, but the program that opens them on a double click stays what it was. The app does
not start with the system: it has nothing to do there.

## 11. Damaged files are normal

Audiobooks come from everywhere. Every length in a file is checked before it is used, a decoder that panics costs one packet and not the program (therefore
`panic = "unwind"`), and more than 5 % of damaged packets is an error instead of a bad book. One broken detail costs only this detail: the list is repaired before the library
gets it (`tags.rs`). Books joined from parts with different sound descriptions keep them, but cannot be converted.