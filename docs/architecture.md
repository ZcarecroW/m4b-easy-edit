# Architecture

```
src/                 interface: Vue 3, Nuxt UI 4. Shows and asks, never touches a file.
src-tauri/           the app: windows, commands, jobs, player, updates
crates/m4b/          the engine: reads, converts and writes audiobooks. No window, no Tauri.
crates/fdk/          safe Rust around Fraunhofer's encoders (C, C++) and decoder (Rust)
vendor/fdk-aac/      Fraunhofer's source, unchanged
```

All Rust code is one Cargo workspace with its root in `src-tauri/`.

## The engine (`crates/m4b`)

| Module | What |
|---|---|
| `mp4/` | the file as a tree of boxes (`node`), the sound track with its packets and times (`track`), new boxes (`build`) |
| `chapters`, `tags`, `cover` | chapters from text tracks and `chpl`; details; pictures, checked and made smaller |
| `sound` | any stretch of the recording as samples, whatever codec is inside; damaged packets become silence |
| `settings` | what can be chosen for a recording, and what comes out of it (`Plan`) |
| `level` | loudness over the whole book, volume with a limiter |
| `convert` | cuts the book into parts, encodes them on all cores, returns the packets in order |
| `save` | writes the new file, checks it, puts it in its place |
| `preview` | a passage as it is and as it would become |
| `testing` | makes audiobooks out of nothing, for all tests |

How a conversion runs: `measure` (only if needed) reads the whole book once for its loudness. `Conversion` decides where the parts begin. `work::in_order` runs
them on several threads and hands the results over in order, so memory stays small however long the book is. `save` writes them behind each other, then the index.

## The app (`src-tauri/src`)

| Module | What |
|---|---|
| `library` | the opened books. The interface knows them only by number. |
| `saving` | one job: convert, write, replace |
| `player` | plays original and new sound side by side, switching without a gap |
| `updates` | looks for updates, loads and installs them |
| `jobs` | cancelling, full speed while somebody waits, keeping the PC awake |
| `background`, `system`, `efficiency`, `hardening`, `window`, `standin` | from the fabula.vision starter: sleeping interface, energy, protection |

Commands are in `commands.rs`, their TypeScript types are generated into `src/bindings/` by `cargo test`. Progress comes through channels. Covers come through
the address `cover://`, not as text.

## Security

Audiobooks and pictures are input from strangers: they are parsed only in Rust, every length is checked, pictures are decoded by three memory-safe decoders with
a limit for their size. The interface runs under a strict content security policy, has no access to the file system and may call only what
`capabilities/default.json` lists. The C and C++ code (the encoders) gets nothing but samples and numbers that Rust has checked; reading a file never reaches it.

## Tests

| | |
|---|---|
| `crates/fdk/tests` | encoders and decoder against each other, delays |
| `crates/m4b/tests` | whole books: conversion, joints, all 769 combinations of settings, loudness, and FFmpeg as a judge from outside (`M4B_FFMPEG`); `strange` = files as other programs write them |
| `src-tauri/src/**` | saving, replacing, opening, updates, player |
| `src/**/*.test.ts` | the interface with a made-up Rust side |
| `e2e/` | the real app with real files, accessibility, both colour modes, largest zoom |