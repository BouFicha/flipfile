//! Install / uninstall the right-click menu (HKCU only) and locate ffmpeg.

use std::env;
use std::path::PathBuf;
use std::process::Stdio;

use crate::convert::GROUPS;

const VERB: &str = "FlipFile";

/// Add (or remove) the "Convert to" menu. Returns a line to show the user.
pub fn menu(remove: bool) -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    import_reg(&reg_file(&exe.to_string_lossy(), remove))?;
    if remove {
        return Ok("Removed the right-click menu.".into());
    }
    let count: usize = GROUPS.iter().map(|(src, _)| src.len()).sum();
    Ok(format!(
        "Added \"Convert to\" for {count} file types.\nThe menu runs {}. Keep the exe there, or run install again after moving it.",
        exe.display()
    ))
}

fn import_reg(script: &str) -> Result<(), String> {
    let path = env::temp_dir().join(format!("flipfile-{}.reg", std::process::id()));
    // .reg "Version 5.00" files are UTF-16LE with a BOM
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(script.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let status = crate::hidden("reg")
        .arg("import")
        .arg(&path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::fs::remove_file(&path);
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("reg import failed ({s})")),
        Err(e) => Err(format!("could not run reg.exe: {e}")),
    }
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

/// Prefer an ffmpeg.exe sitting next to flipfile.exe (portable), else PATH.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let local = env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("ffmpeg.exe")))
        .filter(|p| p.is_file());
    let ffmpeg = local.unwrap_or_else(|| PathBuf::from("ffmpeg"));
    crate::hidden(&ffmpeg)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
        .then_some(ffmpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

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
