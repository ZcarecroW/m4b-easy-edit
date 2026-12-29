<p align="center"><img src="src-tauri/icons/128x128.png" width="96" alt=""></p>
<h1 align="center">M4B Easy Edit</h1>
<p align="center">Change the audio format and quality of audiobooks in M4B format. For Windows and Linux.</p>
<p align="center"><a href="https://github.com/ZcarecroW/m4b-easy-edit/releases/latest">Download</a> · <a href="README.de.md">Deutsch</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="The window of M4B Easy Edit: opened audiobooks on the left, the choice of audio format and quality on the right">
</picture>

## What it does

- **Audio format and quality.** Choose a format and one of four levels, or set bitrate, channels and sample rate exactly. The app says before how large the
  new file will be.
- **Listen before you convert.** Play any passage and switch between the original and the new sound at the same word.
- **Usual volume.** Makes books that are too quiet or too loud as loud as other audiobooks (−18 LUFS), without distortion.
- **Title, cover and chapters.** Edit the details, move, rename, add and remove chapters. The sound is not touched for that.
- **Many books at once.** Open several files or a whole folder and give all of them the same sound.
- **Fast.** It uses every core of the processor: an hour of audiobook takes about 5 to 25 seconds on a PC from 2017, depending on the format.

## Which format?

| Format | Good for | Plays on | One hour in level "Good" |
|---|---|---|---|
| **HE-AAC** | almost everything | nearly all devices and programs | 14 MB mono, 22 MB stereo |
| **AAC-LC** | very old devices | everything | 29 MB mono, 43 MB stereo |
| **xHE-AAC** | the smallest files, made for speech | iPhone and iPad from iOS 13, Android from 9, Windows 11, Mac from 10.15. **Not** VLC and many other players on computers | 11 MB mono, 14 MB stereo |

Most audiobooks are spoken by one person: mono sounds just as good there and needs less space. Converting never makes the sound better than the original, so
there is nothing to gain from a higher bitrate than the file has.

The app reads books with AAC, HE-AAC, xHE-AAC, ALAC, FLAC and MP3 inside. It can neither play nor convert copy-protected files.

## What it promises

- **The original is safe.** The new book is written completely and checked before anything else happens. Unless you say otherwise, it is a new file next to the
  original. If you let it replace the original, that one goes to the recycle bin.
- **Nothing is converted by accident.** The sound stays exactly as it is until you choose a format.
- **What the app does not know, it keeps.** Details that other programs have put into the file survive.
- **Your books stay with you.** No account, no telemetry. The app only asks GitHub for updates, and you can turn that off.

## Install

**Windows 10 or 11** (64 bit): download `…_x64-setup.exe` from the [latest release](https://github.com/ZcarecroW/m4b-easy-edit/releases/latest). No administrator
rights needed. Windows may say that it protected your PC, because the program is not signed with a paid certificate: "More info", then "Run anyway".

**Linux** (64 bit, from Ubuntu 22.04 or Debian 12 on):

| File | How |
|---|---|
| `.AppImage` | make it executable (`chmod +x`) and start it. Updates itself without a password. |
| `.deb` | `sudo apt install ./…_amd64.deb` |
| `.rpm` | `sudo dnf install ./….x86_64.rpm` |

To be sure where a file comes from: GitHub builds it from the source you see here, and `gh attestation verify <file> -R ZcarecroW/m4b-easy-edit` proves it.

### Updates

"Check for updates" in the menu, or by itself: at the start, every 6 hours, daily, weekly or never, as you set it. The app can also load and install updates
without asking; then it does so when you close it (not with `.deb` and `.rpm`: there your system asks for the password). Every update is checked against a key that is not on GitHub.

## Build

[Rust](https://rustup.rs), Node LTS, [pnpm](https://pnpm.io) and a C++ compiler. On Linux also the packages from [ci.yml](.github/workflows/ci.yml).

```
pnpm install
pnpm tauri dev      # run
pnpm check          # lint, build, types, tests
pnpm test:e2e       # the real app with real files (Windows: not as administrator)
```

Design: [docs/architecture.md](docs/architecture.md), decisions: [docs/decisions.md](docs/decisions.md).

## Legal

MIT licence, © 2026 ZcarecroW. It does not cover:

- the AAC codecs in [vendor/fdk-aac](vendor/README.md): Fraunhofer FDK AAC, © Fraunhofer IIS, under Fraunhofer's own licence. You may use and pass them on, but
  the licence **does not include patents**. Who wants to use the code in a product of their own should read it first.
- the icons: [Nucleo](https://nucleoapp.com), © Nucleo.

The licences of everything the program is made of lie next to it (`LICENCES.txt`) and [here](src-tauri/LICENCES.txt).