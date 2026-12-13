# flipfile plan

## Goal

Anyone on Windows can change a file's format in two clicks, without knowing what a codec, a terminal, or ffmpeg is.

**Who it's for:** people who today google "mov to mp4 free" and upload private files to ad-filled sites. Students, office workers, parents sending videos, anyone making a GIF.

## v1.0: "download, double-click, done"

Acceptance, each item observable on a clean Windows 10/11 user account:

1. **Setup.** Double-clicking the downloaded `flipfile.exe` explains what it does and offers *Install*. Install copies it to `%LOCALAPPDATA%\Programs\flipfile`, adds the **Convert to** menu, and lists flipfile under *Settings → Apps*. No admin prompt.
2. **ffmpeg.** If ffmpeg is missing, setup offers to install it with one click (via winget) and the menu works right away, with no sign-out or Explorer restart.
3. **Converting.** Picking a format shows no console window. A short job (an image) finishes silently. A long job (a video) shows a native progress dialog with a percentage and *Cancel*. Cancel removes the half-written file.
4. **Errors.** A failed conversion shows a plain-language dialog with ffmpeg's last lines under *Details*.
5. **Uninstall.** *Settings → Apps → flipfile → Uninstall* removes the menu, the Apps entry, and the installed exe.
6. **Identity.** The exe, the menu, the dialogs and the Apps entry all carry the flipfile icon and name. The README has the logo.
7. **Terminal.** `flipfile <format> <files…>` still works and prints results.
8. **Release.** `flipfile.exe` is attached to a GitHub release built by CI.

**Not in v1.0:** a main app window, settings, a quality picker, a bundled ffmpeg (it's ~100 MB and has license obligations), macOS or Linux, the Windows 11 compact menu.

## v1.1: "the conversions people actually need"

- Shrink a video for sharing (fits under 25 MB for Discord, email, WhatsApp)
- Image resize presets (50%, 1920 px, 1080 px)
- Documents → PDF when LibreOffice is installed
- Multi-select: one dialog and one queue instead of a window per file
- `winget install flipfile`

## Later

- Entry in the Windows 11 compact menu (needs a signed sparse package)
- Translations

## Architecture

One crate, one exe, Windows GUI subsystem (no console window).

| Module | Owns |
| ------ | ---- |
| `main.rs` | argument dispatch, terminal vs. Explorer mode |
| `convert.rs` | format table, ffmpeg presets, output naming (never overwrite), running ffmpeg with progress and cancel |
| `setup.rs` | install / uninstall: self-copy, registry (`HKCU` only), Apps entry, finding and installing ffmpeg |
| `ui.rs` | native Windows dialogs (TaskDialog): confirmations, progress, errors |
| `build.rs` | embeds icon, version info, and the manifest (themed controls, DPI awareness) |

Dependencies: `windows-sys` (Win32 calls), `winresource` (build only). Nothing else.

Rules:
- Never overwrite or delete a user's file. Only remove files flipfile itself created.
- Registry writes stay under `HKEY_CURRENT_USER`.
- Every child process (`ffmpeg`, `reg`, `winget`) runs with no console window.
