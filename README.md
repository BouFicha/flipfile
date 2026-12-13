# flipfile

**Right-click any video, audio, or image file in Windows Explorer → Convert to → pick a format. Done.**

No app to open, no upload site, no ads. A single ~240 KB exe that hands the work to [ffmpeg](https://ffmpeg.org).

[![ci](https://github.com/BouFicha/flipfile/actions/workflows/ci.yml/badge.svg)](https://github.com/BouFicha/flipfile/actions/workflows/ci.yml)
[![license: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

```
 holiday.mov          ┌───────────────────────┐
 ─────────────────►   │ Open                  │
   right-click        │ Convert to          ► │──┐  ┌──────┐
                      │ Copy                  │  └─►│ GIF  │
                      └───────────────────────┘     │ MKV  │
                                                    │ MP3  │  ──►  holiday.mp3
                                                    │ MP4  │
                                                    │ WAV  │
                                                    │ WEBM │
                                                    └──────┘
```

## Why

Converting a file shouldn't mean googling "mov to mp4 free", uploading your private video to a stranger's server, and waiting behind a progress bar full of ads. Your PC can already do it. flipfile just puts it where you look first: the right-click menu.

- **Tiny**: one ~240 KB exe, no runtime, no installer, no background process.
- **Private**: everything happens on your PC. Nothing is uploaded.
- **Safe**: the result goes next to the original. Existing files are never overwritten (`clip.mp3` becomes `clip (1).mp3`).
- **Clean**: installs for your user only (no admin), and `flipfile uninstall` removes every registry key it added.

## What it converts

| Right-click a…                                         | Convert to                       |
| ------------------------------------------------------ | -------------------------------- |
| Video: mp4 mkv mov avi webm wmv flv m4v 3gp            | MP4 · MKV · WEBM · GIF · MP3 · WAV |
| Animated GIF                                           | MP4 · WEBM · PNG (first frame)   |
| Audio: mp3 wav flac m4a aac ogg opus wma               | MP3 · WAV · FLAC · M4A · OGG     |
| Image: png jpg jpeg webp bmp tif tiff                  | PNG · JPG · WEBP · BMP · ICO     |

Sensible defaults, no settings to learn:

| Format | What you get |
| ------ | ------------ |
| MP4    | H.264 + AAC, plays everywhere (phones, WhatsApp, PowerPoint), web-optimized |
| MKV    | Remux only: instant and lossless |
| WEBM   | VP9 + Opus, small files for the web |
| GIF    | 12 fps, max 720 px wide, optimized palette, loops forever |
| MP3    | High-quality VBR (~190 kbps) |
| JPG    | Quality 2 (near-lossless) |
| WEBP   | Quality 85 |
| ICO    | Fits in 256×256, ready for Windows shortcuts and favicons |

## Install

1. **Get ffmpeg** (one time). Open a terminal and run:
   ```
   winget install Gyan.FFmpeg
   ```
   Or put `ffmpeg.exe` in the same folder as `flipfile.exe` for a fully portable setup.
2. **Download `flipfile.exe`** from [Releases](https://github.com/BouFicha/flipfile/releases) and move it somewhere permanent, for example `C:\Tools\flipfile.exe`.
3. **Add the menu**. Open a terminal in that folder and run:
   ```
   flipfile install
   ```

That's it. Right-click a file and look for **Convert to**.

> **Windows 11:** the classic menu entries live under **Show more options** (or hold **Shift** while right-clicking).

## Use it from the terminal too

```
flipfile mp3 lecture.mp4
flipfile webp *.png
flipfile gif "screen recording.mp4"
```

Several files at once are fine. Each one is converted in turn, and one failure doesn't stop the rest.

## Uninstall

```
flipfile uninstall
```

Then delete the exe. Nothing else is left behind.

## How it works

`flipfile install` writes a small registry script and imports it with `reg.exe`. For each supported extension it adds a cascading menu under
`HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.<ext>\shell\FlipFile`.
Each menu item runs `flipfile.exe <format> "<file>"`, which calls ffmpeg with the preset for that format and writes the result next to the original.

If a conversion fails, the console window stays open so you can read why. On success it closes by itself.

## Build from source

Requires [Rust](https://rustup.rs). No dependencies beyond the standard library.

```
git clone https://github.com/BouFicha/flipfile
cd flipfile
cargo test
cargo build --release   # target\release\flipfile.exe
```

## Roadmap

- Documents: DOCX / ODT / PPTX → PDF (via LibreOffice, when installed)
- Images: resize and "compress for email" entries
- Video: "shrink to under 25 MB" for Discord and email
- Entry in the Windows 11 compact menu (needs a signed package)
- `winget install flipfile`

Ideas and pull requests welcome. Open an issue first for anything big.

## License

[MIT](LICENSE). ffmpeg is a separate project with its own license. flipfile only runs it.
