//! flipfile: right-click a file in Explorer, pick "Convert to", get a new file next to it.
//! One small exe. ffmpeg does the encoding.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const VERB: &str = "FlipFile";
const HELP: &str = "\
flipfile: convert files from the Explorer right-click menu

USAGE
  flipfile install              add \"Convert to\" to the right-click menu (current user)
  flipfile uninstall            remove it again
  flipfile <format> <file>...   convert files, e.g. flipfile mp3 talk.mp4

Output goes next to the input. Existing files are never overwritten.
Needs ffmpeg on PATH or ffmpeg.exe next to flipfile.exe.
";

/// (source extensions, formats offered for them). Each source extension appears once.
const GROUPS: &[(&[&str], &[&str])] = &[
    (
        &["mp4", "mkv", "mov", "avi", "webm", "wmv", "flv", "m4v", "3gp"],
        &["mp4", "mkv", "webm", "gif", "mp3", "wav"],
    ),
    (&["gif"], &["mp4", "webm", "png"]),
    (
        &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"],
        &["mp3", "wav", "flac", "m4a", "ogg"],
    ),
    (
        &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
        &["png", "jpg", "webp", "bmp", "ico"],
    ),
];

/// ffmpeg output options per target format.
fn encode_args(target: &str) -> Option<&'static [&'static str]> {
    Some(match target {
        "mp4" => &[
            "-c:v", "libx264", "-crf", "23", "-preset", "medium", "-pix_fmt", "yuv420p",
            // x264 needs even dimensions
            "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2",
            "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart",
        ],
        // remux only: fast and lossless
        "mkv" => &["-c:v", "copy", "-c:a", "copy", "-sn"],
        "webm" => &["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-c:a", "libopus"],
        "gif" => &[
            "-vf", "fps=12,scale='min(720,iw)':-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
            "-loop", "0",
        ],
        "mp3" => &["-vn", "-c:a", "libmp3lame", "-q:a", "2"],
        "wav" | "flac" => &["-vn"],
        "m4a" => &["-vn", "-c:a", "aac", "-b:a", "192k"],
        "ogg" => &["-vn", "-c:a", "libvorbis", "-q:a", "5"],
        "png" | "bmp" => &["-frames:v", "1"],
        "jpg" => &["-frames:v", "1", "-q:v", "2"],
        "webp" => &["-frames:v", "1", "-c:v", "libwebp", "-quality", "85"],
        "ico" => &[
            "-frames:v", "1",
            "-vf", "scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease",
        ],
        _ => return None,
    })
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let first = args.first().and_then(|a| a.to_str()).unwrap_or("").to_ascii_lowercase();
    let result = match first.as_str() {
        "" | "help" | "-h" | "--help" => {
            print!("{HELP}");
            Ok(())
        }
        "-v" | "--version" => {
            println!("flipfile {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "install" => setup(false),
        "uninstall" => setup(true),
        target => convert_all(target, &args[1..]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            pause_if_own_console();
            ExitCode::FAILURE
        }
    }
}

fn convert_all(target: &str, files: &[OsString]) -> Result<(), String> {
    if encode_args(target).is_none() {
        return Err(format!("unknown format '{target}'. Run `flipfile help`."));
    }
    if files.is_empty() {
        return Err("no input files given".into());
    }
    let ffmpeg = find_ffmpeg()?;
    let mut failed = 0;
    for file in files {
        let input = Path::new(file);
        match convert(&ffmpeg, input, target) {
            Ok(out) => println!("ok   {} -> {}", input.display(), out.display()),
            Err(e) => {
                eprintln!("fail {}: {e}", input.display());
                failed += 1;
            }
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} of {} file(s) failed", files.len())),
    }
}

fn convert(ffmpeg: &Path, input: &Path, target: &str) -> Result<PathBuf, String> {
    if !input.is_file() {
        return Err("file not found".into());
    }
    let out = free_output_path(input, target);
    let status = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-stats", "-n", "-i"])
        .arg(input)
        .args(encode_args(target).unwrap_or_default())
        .arg(&out)
        .status()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if status.success() {
        Ok(out)
    } else {
        // `out` was free before we started, so this only removes our own partial file
        let _ = std::fs::remove_file(&out);
        Err(format!("ffmpeg failed ({status})"))
    }
}

/// `dir/name.ext`, or `dir/name (1).ext`, `(2)`... if taken.
fn free_output_path(input: &Path, ext: &str) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new(""));
    let stem = input.file_stem().unwrap_or_default();
    let name = |suffix: String| {
        let mut n = stem.to_os_string();
        n.push(format!("{suffix}.{ext}"));
        dir.join(n)
    };
    let mut path = name(String::new());
    let mut i = 1;
    while path.exists() {
        path = name(format!(" ({i})"));
        i += 1;
    }
    path
}

/// Prefer an ffmpeg.exe sitting next to flipfile.exe (portable), else PATH.
fn find_ffmpeg() -> Result<PathBuf, String> {
    let local = env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("ffmpeg.exe")))
        .filter(|p| p.is_file());
    let ffmpeg = local.unwrap_or_else(|| PathBuf::from("ffmpeg"));
    let found = Command::new(&ffmpeg)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if found {
        Ok(ffmpeg)
    } else {
        Err("ffmpeg not found. Install it with `winget install Gyan.FFmpeg`, \
             or put ffmpeg.exe next to flipfile.exe."
            .into())
    }
}

fn setup(remove: bool) -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let reg = reg_file(&exe.to_string_lossy(), remove);
    let path = env::temp_dir().join(format!("flipfile-{}.reg", std::process::id()));
    // .reg "Version 5.00" files are UTF-16LE with a BOM
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(reg.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let status = Command::new("reg")
        .arg("import")
        .arg(&path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::fs::remove_file(&path);
    match status {
        Ok(s) if s.success() && remove => println!("Removed the right-click menu."),
        Ok(s) if s.success() => {
            let count: usize = GROUPS.iter().map(|(src, _)| src.len()).sum();
            println!("Added \"Convert to\" for {count} file types.");
            println!("The menu runs {}. Keep the exe there, or run install again after moving it.", exe.display());
        }
        Ok(s) => return Err(format!("reg import failed ({s})")),
        Err(e) => return Err(format!("could not run reg.exe: {e}")),
    }
    Ok(())
}

/// Registry script adding (or deleting) a cascading "Convert to" menu per extension, current user only.
fn reg_file(exe: &str, remove: bool) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut r = String::from("Windows Registry Editor Version 5.00\r\n");
    for (sources, targets) in GROUPS {
        for src in *sources {
            let key = format!(
                r"HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.{src}\shell\{VERB}"
            );
            if remove {
                r += &format!("\r\n[-{key}]\r\n");
                continue;
            }
            r += &format!(
                "\r\n[{key}]\r\n\"MUIVerb\"=\"Convert to\"\r\n\"SubCommands\"=\"\"\r\n\"Icon\"=\"{}\"\r\n",
                esc(exe)
            );
            for t in targets.iter().filter(|t| *t != src) {
                let cmd = format!("\"{exe}\" {t} \"%1\"");
                r += &format!(
                    "\r\n[{key}\\shell\\{t}]\r\n\"MUIVerb\"=\"{}\"\r\n\r\n[{key}\\shell\\{t}\\command]\r\n@=\"{}\"\r\n",
                    t.to_uppercase(),
                    esc(&cmd)
                );
            }
        }
    }
    r
}

/// Launched from Explorer, the console window closes on exit. Keep errors readable.
fn pause_if_own_console() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        }
        let mut ids = [0u32; 2];
        // 1 = we are the only process on this console, so nobody else will show the error
        if unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 2) } == 1 {
            eprintln!("\nPress Enter to close.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_format_has_encoder_args() {
        for (_, targets) in GROUPS {
            for t in *targets {
                assert!(encode_args(t).is_some(), "{t}");
            }
        }
    }

    #[test]
    fn source_extensions_are_unique() {
        let mut all: Vec<_> = GROUPS.iter().flat_map(|(s, _)| s.iter()).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn output_path_never_reuses_existing_file() {
        let dir = env::temp_dir().join(format!("flipfile-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("clip.mp4");
        assert_eq!(free_output_path(&input, "mp3"), dir.join("clip.mp3"));
        std::fs::write(dir.join("clip.mp3"), b"").unwrap();
        assert_eq!(free_output_path(&input, "mp3"), dir.join("clip (1).mp3"));
        std::fs::write(dir.join("clip (1).mp3"), b"").unwrap();
        assert_eq!(free_output_path(&input, "mp3"), dir.join("clip (2).mp3"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reg_file_escapes_paths_and_skips_same_format() {
        let r = reg_file(r"C:\Tools\flipfile.exe", false);
        assert!(r.contains(r#"@="\"C:\\Tools\\flipfile.exe\" mp3 \"%1\"""#));
        assert!(!r.contains(r"\.mp3\shell\FlipFile\shell\mp3]"));
        assert!(r.contains(r"\.mp4\shell\FlipFile\shell\mp3]"));
        let del = reg_file("x", true);
        assert!(del.contains(r"[-HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.png\shell\FlipFile]"));
    }
}
