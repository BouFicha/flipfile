<p align="center">
  <img src="assets/logo.svg" width="112" alt="flipfile logo">
</p>

<h1 align="center">flipfile</h1>

<p align="center"><b>Right-click. Convert. Done.</b></p>

<p align="center">
  <a href="https://github.com/BouFicha/flipfile/actions/workflows/ci.yml"><img src="https://github.com/BouFicha/flipfile/actions/workflows/ci.yml/badge.svg" alt="ci"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-FF5A1F.svg" alt="license: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-16161D.svg" alt="Windows 10 | 11">
</p>

Right-click any video, audio, or image file in Windows Explorer, choose **Convert to**, and pick a format.
No app to open, no upload site, no ads. A single small exe (~300 KB) that hands the work to [ffmpeg](https://ffmpeg.org).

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

- **Tiny**: one ~300 KB exe, no runtime, no installer, no background process.
- **Private**: everything happens on your PC. Nothing is uploaded.
- **Safe**: the result goes next to the original. Existing files are never overwritten (`clip.mp3` becomes `clip (1).mp3`).
- **Clean**: installs for your user only (no admin), and `flipfile uninstall` removes every registry key it added.

## Four ways in

| Do this | You get |
| --- | --- |
| Right-click a file → **Open in flipfile…** | The Flip panel, at your cursor |
| Right-click a file → **Convert to ›** | Every action in a classic submenu, one click |
| Select many files → **Send to → flipfile** | One panel for all of them |
| Open **flipfile** from Start | A drop zone: drag files onto it |

Selected 20 files and chose *Open in flipfile…*? You still get **one** panel, not twenty.

## The Flip panel

A small panel right at your cursor: the file, its size, every quick action with a one-line explanation, and the formats it can become.

- **Type to search**: `small`, `noise`, `gif`…
- **Arrows + Enter** to pick, **Esc** or click away to close
- Follows Windows light and dark mode, sharp on any display scale
- Opens in about 50 ms. It's a native window, not a web page.

## What it does

**Quick actions**: say what you want, not which codec.

| Right-click a… | Quick actions | Saved as |
| --- | --- | --- |
| Video | **Smaller for sharing**: under 25 MB for WhatsApp, Discord, email | `holiday (small).mp4` |
|       | **Remove sound**: instant, picture untouched | `holiday (muted).mov` |
|       | **Rotate right**: fix sideways phone videos | `holiday (rotated).mp4` |
|       | **Save a still**: the best-looking frame as a picture | `holiday (still).png` |
| Audio | **Even out volume**: same loudness from start to end | `talk (leveled).mp3` |
|       | **Reduce background noise**: cleaner voice notes | `talk (clean).mp3` |
| Image | **Smaller for email**: JPG, max 1600 px, hidden data removed | `photo (small).jpg` |
|       | **Remove location & camera info**: strip GPS before you share | `photo (clean).jpg` |
|       | **Half size** · **Fit 1920 px** · **Rotate right** | `photo (half).jpg` … |

**Convert to**: plain format changes.

| Right-click a… | Convert to |
| --- | --- |
| Video: mp4 mkv mov avi webm wmv flv m4v 3gp | MP4 · MKV · WEBM · GIF · MP3 · WAV |
| Animated GIF | MP4 · WEBM · PNG · Save a still |
| Audio: mp3 wav flac m4a aac ogg opus wma | MP3 · WAV · FLAC · M4A · OGG |
| Image: png jpg jpeg webp bmp tif tiff | PNG · JPG · WEBP · BMP · ICO |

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

1. **Download `flipfile.exe`** from [Releases](https://github.com/BouFicha/flipfile/releases).
2. **Double-click it** and choose **Install**.
3. If ffmpeg isn't on your PC yet, flipfile offers to install it (free, via Windows Package Manager). Click **Install ffmpeg**.

That's it. Right-click a file and look for **Convert to**.

Prefer to manage ffmpeg yourself? `winget install Gyan.FFmpeg`, Scoop, Chocolatey, or an `ffmpeg.exe` dropped into the flipfile folder all work. flipfile finds them even before you sign out and back in.

flipfile installs for your account only, into `%LOCALAPPDATA%\Programs\flipfile`, so it needs no admin rights. It also appears in **Settings → Apps**. To update, download the new version and double-click it.

> **Windows 11:** the classic menu entries live under **Show more options** (or hold **Shift** while right-clicking).

## Use it from the terminal too

```
flipfile mp3 lecture.mp4
flipfile small "screen recording.mp4"
flipfile clean IMG_2041.jpg IMG_2042.jpg
flipfile webp *.png
```

Run `flipfile help` for every action name. Several files at once are fine. Each one is converted in turn, and one failure doesn't stop the rest.

In PowerShell and cmd the prompt may come back before the output, because flipfile is a windowed app. Pipe it (`flipfile mp3 a.mp4 | Out-Host`) or use `start /wait` in scripts when you need to wait.

## Uninstall

**Settings → Apps → flipfile → Uninstall**, or run `flipfile uninstall`.
This removes the menu, the Start menu and Send to shortcuts, the Settings entry and the installed exe. Your converted files stay.

## How it works

Install copies the exe to `%LOCALAPPDATA%\Programs\flipfile`, then imports a small registry script with `reg.exe`: an entry under `HKEY_CURRENT_USER\…\Uninstall\flipfile` for Settings → Apps, and, for each supported extension, a cascading menu under
`HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.<ext>\shell\FlipFile`.
Each menu item runs `flipfile.exe <format> "<file>"`, which calls ffmpeg with the preset for that format and writes the result next to the original.

No console window opens. Quick jobs (most images) just finish. Longer ones show a small progress dialog with **Cancel**, which also removes the half-written file. If something goes wrong, a dialog says what happened, with ffmpeg's own message under **Details**.

## Build from source

Requires [Rust](https://rustup.rs) and the Windows SDK (for `rc.exe`, which embeds the icon). The only dependency is `windows-sys`.

```
git clone https://github.com/BouFicha/flipfile
cd flipfile
cargo test
cargo build --release   # target\release\flipfile.exe
```

## Roadmap

See [docs/PLAN.md](docs/PLAN.md) and the [milestones](https://github.com/BouFicha/flipfile/milestones).

- **v1.0**: double-click setup, no console window, progress dialog with Cancel, one-click ffmpeg install, clean uninstall from Settings
- **v1.1**: shrink video for sharing (under 25 MB), image resize, documents → PDF, multi-select queue, `winget install`

Ideas and pull requests welcome. Open an issue first for anything big. The look and wording follow [docs/BRAND.md](docs/BRAND.md).

## License

[MIT](LICENSE). ffmpeg is a separate project with its own license. flipfile only runs it.
