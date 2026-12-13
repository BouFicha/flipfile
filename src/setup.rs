//! Install / uninstall (current user only): copy to %LOCALAPPDATA%\Programs\flipfile,
//! the "Convert to" menu, the Settings → Apps entry, and locating ffmpeg.

use std::env;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::convert::GROUPS;
use crate::ui;

const VERB: &str = "FlipFile";
const APP_KEY: &str =
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\flipfile";

const INSTALL: i32 = 100;
const REPAIR: i32 = 101;
const UNINSTALL: i32 = 102;

fn install_dir() -> Result<PathBuf, String> {
    env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Programs").join("flipfile"))
        .ok_or_else(|| "LOCALAPPDATA is not set".into())
}

fn installed_exe() -> Result<PathBuf, String> {
    Ok(install_dir()?.join("flipfile.exe"))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn running_installed() -> bool {
    match (env::current_exe(), installed_exe()) {
        (Ok(me), Ok(inst)) => same_file(&me, &inst),
        _ => false,
    }
}

/// Copy this exe into place (install or upgrade) and register the menu and the Apps entry.
pub fn install() -> Result<String, String> {
    let me = env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir()?;
    let exe = installed_exe()?;
    if !same_file(&me, &exe) {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        // copy beside, then swap: a failed copy never leaves a broken flipfile.exe behind
        let staged = dir.join("flipfile.exe.new");
        std::fs::copy(&me, &staged).map_err(|e| format!("Couldn't copy flipfile: {e}"))?;
        std::fs::rename(&staged, &exe).map_err(|e| {
            let _ = std::fs::remove_file(&staged);
            format!("Couldn't replace the installed flipfile. Wait for running conversions to finish, then try again. ({e})")
        })?;
    }
    let size_kb = std::fs::metadata(&exe).map(|m| m.len() / 1024).unwrap_or(0);
    let exe_s = exe.to_string_lossy();
    import_reg(&format!(
        "{}{}",
        menu_reg(&exe_s, false),
        apps_reg(&exe_s, &dir.to_string_lossy(), size_kb, false)
    ))?;
    Ok(format!("Installed to {}", exe.display()))
}

/// Remove the menu, the Apps entry, and the installed exe. Deletes nothing flipfile didn't create.
pub fn uninstall() -> Result<String, String> {
    import_reg(&format!(
        "{}{}",
        menu_reg("", true),
        apps_reg("", "", 0, true)
    ))?;
    let (dir, exe) = (install_dir()?, installed_exe()?);
    if running_installed() {
        // a running exe can't delete itself: let a hidden cmd do it once we've exited.
        // rmdir without /s only removes the folder if it's empty.
        let script = format!(
            "ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"",
            exe.display(),
            dir.display()
        );
        crate::hidden("cmd")
            .arg("/c")
            .raw_arg(&script)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else if exe.is_file() {
        std::fs::remove_file(&exe)
            .map_err(|e| format!("Couldn't delete {}: {e}", exe.display()))?;
        let _ = std::fs::remove_dir(&dir); // only if empty
    }
    Ok("flipfile was removed.".into())
}

/// Double-click with no arguments: offer install / update, or repair / uninstall.
pub fn wizard() -> Result<(), String> {
    let version = env!("CARGO_PKG_VERSION");
    if running_installed() {
        let choice = ui::choose(
            &format!("flipfile {version} is installed"),
            "Right-click a video, audio or image file and choose Convert to.\n\
             On Windows 11 it's under Show more options.",
            &[
                (REPAIR, "Repair\nAdd the right-click menu again"),
                (UNINSTALL, "Uninstall\nRemove the menu and flipfile"),
            ],
        );
        match choice {
            REPAIR => done(install()?),
            UNINSTALL => done(uninstall()?),
            _ => {}
        }
        return Ok(());
    }
    let update = installed_exe()?.is_file();
    let (heading, button) = if update {
        (
            "Update flipfile?",
            format!("Update to {version}\nReplace the installed version"),
        )
    } else {
        (
            "Add flipfile to your right-click menu?",
            "Install\nFor your account only, no admin needed".to_string(),
        )
    };
    let choice = ui::choose(
        heading,
        "flipfile adds \"Convert to\" to the right-click menu of videos, audio files and images. \
         Converted files are saved next to the original, and nothing is ever overwritten.",
        &[(INSTALL, &button)],
    );
    if choice == INSTALL {
        install()?;
        ui::message(
            ui::Icon::App,
            "flipfile is ready",
            "Right-click any video, audio or image file and choose Convert to.\n\
             On Windows 11 it's under Show more options.",
            None,
        );
    }
    Ok(())
}

fn done(msg: String) {
    ui::message(ui::Icon::App, &msg, "", None);
}

fn import_reg(script: &str) -> Result<(), String> {
    let path = env::temp_dir().join(format!("flipfile-{}.reg", std::process::id()));
    // .reg "Version 5.00" files are UTF-16LE with a BOM
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(format!("Windows Registry Editor Version 5.00\r\n{script}").encode_utf16())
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

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Registry script lines adding (or deleting) a cascading "Convert to" menu per extension.
fn menu_reg(exe: &str, remove: bool) -> String {
    let mut r = String::new();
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

/// The Settings → Apps (Add/Remove Programs) entry.
fn apps_reg(exe: &str, dir: &str, size_kb: u64, remove: bool) -> String {
    if remove {
        return format!("\r\n[-{APP_KEY}]\r\n");
    }
    let uninstall = format!("\"{exe}\" uninstall");
    format!(
        "\r\n[{APP_KEY}]\r\n\
         \"DisplayName\"=\"flipfile\"\r\n\
         \"DisplayVersion\"=\"{}\"\r\n\
         \"Publisher\"=\"BouFicha\"\r\n\
         \"DisplayIcon\"=\"{}\"\r\n\
         \"InstallLocation\"=\"{}\"\r\n\
         \"UninstallString\"=\"{}\"\r\n\
         \"URLInfoAbout\"=\"https://github.com/BouFicha/flipfile\"\r\n\
         \"NoModify\"=dword:00000001\r\n\
         \"NoRepair\"=dword:00000001\r\n\
         \"EstimatedSize\"=dword:{:08x}\r\n",
        env!("CARGO_PKG_VERSION"),
        esc(exe),
        esc(dir),
        esc(&uninstall),
        size_kb
    )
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
    fn menu_reg_escapes_paths_and_skips_same_format() {
        let r = menu_reg(r"C:\Tools\flipfile.exe", false);
        assert!(r.contains(r#"@="\"C:\\Tools\\flipfile.exe\" mp3 \"%1\"""#));
        assert!(!r.contains(r"\.mp3\shell\FlipFile\shell\mp3]"));
        assert!(r.contains(r"\.mp4\shell\FlipFile\shell\mp3]"));
        let del = menu_reg("", true);
        assert!(del.contains(
            r"[-HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.png\shell\FlipFile]"
        ));
    }

    #[test]
    fn apps_reg_has_uninstall_command_and_hex_size() {
        let r = apps_reg(r"C:\U\flipfile.exe", r"C:\U", 300, false);
        assert!(r.contains(r#""UninstallString"="\"C:\\U\\flipfile.exe\" uninstall""#));
        assert!(r.contains(r#""EstimatedSize"=dword:0000012c"#));
        assert!(apps_reg("", "", 0, true).contains(&format!("[-{APP_KEY}]")));
    }
}
