# M4B Easy Edit

App for Windows and Linux (Tauri 2 + Rust, Vue 3 + Nuxt UI 4, fabula.vision stack) that changes audio format and quality of M4B audiobooks. Public repository, MIT.

`docs/decisions.md` - what was decided and why. `docs/architecture.md` - how it is built. Read both before a larger change.

## Rules

- The original of the user is never lost: `saving.rs` and `crates/m4b/src/save.rs` are the only ways to write a book.
- Audiobooks and pictures are untrusted input: check lengths, never panic, parse them only in Rust.
- `vendor/fdk-aac` stays exactly as published. New version: `node scripts/vendor-fdk.mjs <tag>`.
- What the interface offers comes from `crates/m4b/src/settings.rs`; `tests/settings.rs` proves that the encoders accept all of it.
- Texts in English and German, plain words first. Nothing may be cut off, light and dark are equal.
- No copyrighted audiobooks in the repository, also not as test data: `crates/m4b/src/testing.rs` makes them.
- At most 100 Nucleo icons in `icons/nucleo` (licence limit for public sources).
- After changing dependencies: `pnpm notices`.

## Commands

`pnpm check` - everything before a commit. `pnpm test:e2e` - the real app, not as administrator. `M4B_FFMPEG=<folder>` lets `cargo test` ask FFmpeg, too.
`cargo run --release --manifest-path src-tauri/Cargo.toml -p m4b --features testing --example make_books -- <folder>` - audiobooks for trying things out.
Release: write `.github/release-notes/vX.Y.Z.md` (English, then German behind `<!-- de -->`; below `---` only what is about installing), `pnpm release` (bump, tag, push), wait for the draft, `pnpm release:sign`, test, publish.