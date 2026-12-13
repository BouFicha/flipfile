# flipfile brand

<img src="../assets/logo.svg" width="96" alt="flipfile logo">

## Idea

A file flips into another file. The mark is a page with its corner folded over: the moment it turns into something else. The two arrows say "convert" at sizes where there's room. The orange tile makes it pop out of a grey right-click menu, in both light and dark mode.

## Name

Always lowercase: **flipfile**. One word, even at the start of a sentence ("flipfile converts…"). Never "FlipFile" or "Flip File" in text. The only exception is the registry verb key `FlipFile`, which users never see.

## Colors

| Name | Hex | Use |
| ---- | --- | --- |
| Flip Orange | `#FF5A1F` | Tile, arrows, the one accent per screen |
| Ink | `#16161D` | Folded corner, text on light backgrounds |
| Paper | `#FFFFFF` | Page, text on orange or dark backgrounds |

Orange is an accent, never a text color on white (contrast too low). Use Ink or Paper for text.

## Mark

| File | Use |
| ---- | --- |
| `assets/logo.svg` | Main mark, 32 px and up |
| `assets/logo-small.svg` | 16 to 24 px: no arrows, bigger page, so it stays crisp |
| `assets/wordmark.svg` | Mark + name. Text switches to white in dark mode |
| `assets/flipfile.ico` | App icon: 16, 20, 24, 32, 40, 48, 64, 128, 256 px |
| `assets/logo.png` | 512 px raster for places that can't show SVG |

Rebuild the ICO and PNG after editing an SVG: `python scripts/make_icon.py`.

Keep the tile's rounded square shape and the orange. Don't rotate the mark, add shadows or gradients, or put it on an orange background.

## Type

The UI uses the system font (Segoe UI), so flipfile looks like part of Windows. Wordmark: Segoe UI Variable Display, weight 800, tight letter-spacing.

## Voice

flipfile talks like a helpful friend who knows computers, not like a codec manual.

- **Short and concrete.** "Converting holiday.mov to MP4" not "Transcoding in progress".
- **Verbs first.** "Convert to", "Install", "Remove".
- **No jargon in the UI.** Say "smaller file", "best quality", "plays everywhere". Never CRF, bitrate, codec, or muxing. The README may explain those for the curious.
- **Say what happened and what to do next.** "ffmpeg isn't installed. Install it now? (free, about 100 MB)"
- **No exclamation marks, no emoji, no "Oops".** Errors are calm: what failed, then the fix.
- **Format names in capitals** in menus and dialogs (MP4, GIF, JPG), lowercase in file names and commands.

Tagline: **Right-click. Convert. Done.**
