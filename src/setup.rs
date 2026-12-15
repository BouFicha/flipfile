//! Install / uninstall (current user only): copy to %LOCALAPPDATA%\Programs\flipfile,
//! the "Convert to" menu, the Settings → Apps entry, and locating ffmpeg.

use std::env;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::actions::{ACTIONS, KINDS};
use crate::ui;

const VERB: &str = "FlipFile";
const OPEN_VERB: &str = "FlipFileOpen";
const APP_KEY: &str =
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\flipfile";

const INSTALL: i32 = 100;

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

pub fn running_installed() -> bool {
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
    let note = match create_shortcuts(&exe) {
        Ok(()) => String::new(),
        Err(e) => format!("\n{e}"),
    };
    Ok(format!("Installed to {}{note}", exe.display()))
}

/// Start menu (opens the drop zone) and Send to (opens the panel with every selected file).
fn shortcuts() -> Option<[PathBuf; 2]> {
    let windows = PathBuf::from(env::var_os("APPDATA")?).join("Microsoft").join("Windows");
    Some([
        windows.join("Start Menu").join("Programs").join("flipfile.lnk"),
        windows.join("SendTo").join("flipfile.lnk"),
    ])
}

fn create_shortcuts(exe: &Path) -> Result<(), String> {
    let [start, send_to] = shortcuts().ok_or("APPDATA is not set")?;
    // paths travel in environment variables, so no quoting inside the script; no double quotes either
    const SCRIPT: &str = "$w = New-Object -ComObject WScript.Shell; \
        foreach ($l in @(@($env:FF_START, ''), @($env:FF_SENDTO, 'open'))) { \
        $s = $w.CreateShortcut($l[0]); $s.TargetPath = $env:FF_EXE; $s.Arguments = $l[1]; \
        $s.IconLocation = $env:FF_EXE + ',0'; $s.Description = 'Convert videos, audio and images'; $s.Save() }";
    let ran = crate::hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
        .env("FF_EXE", exe)
        .env("FF_START", &start)
        .env("FF_SENDTO", &send_to)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    match ran && start.is_file() && send_to.is_file() {
        true => Ok(()),
        false => Err("The Start menu and Send to shortcuts couldn't be created.".into()),
    }
}

/// Remove the menu, the Apps entry, and the installed exe. Deletes nothing flipfile didn't create.
pub fn uninstall() -> Result<String, String> {
    import_reg(&format!(
        "{}{}",
        menu_reg("", true),
        apps_reg("", "", 0, true)
    ))?;
    for link in shortcuts().into_iter().flatten() {
        let _ = std::fs::remove_file(link); // ours: fixed names we created
    }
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

/// A downloaded copy, double-clicked: offer install or update. (The installed copy opens the drop zone.)
pub fn wizard() -> Result<(), String> {
    let version = env!("CARGO_PKG_VERSION");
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
        "Right-click a video, audio or image and choose Open in flipfile\u{2026}: make it smaller, \
         remove the sound or hidden photo data, or change its format. New files are saved next to \
         the original, and nothing is ever overwritten.",
        &[(INSTALL, &button)],
    );
    if choice == INSTALL {
        install()?;
        if find_ffmpeg().is_none() && offer_ffmpeg().is_none() {
            return Ok(()); // the menu is in place; conversions will offer ffmpeg again
        }
        ui::message(
            ui::Icon::App,
            "flipfile is ready",
            "Right-click any video, audio or image and choose Open in flipfile\u{2026} or Convert to. \
             On Windows 11 they're under Show more options.\n\n\
             You can also select several files and use Send to \u{2192} flipfile, or open flipfile \
             from Start and drop files on it.",
            None,
        );
    }
    Ok(())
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

/// Registry script lines adding (or deleting) the "Convert to" menu per extension: quick actions,
/// a separator, then formats. Each key is deleted first so upgrades drop entries that no longer exist.
fn menu_reg(exe: &str, remove: bool) -> String {
    let mut r = String::new();
    for (_, exts) in KINDS {
        for ext in *exts {
            let key = format!(
                r"HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.{ext}\shell\{VERB}"
            );
            let open_key = format!(
                r"HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.{ext}\shell\{OPEN_VERB}"
            );
            r += &format!("\r\n[-{key}]\r\n\r\n[-{open_key}]\r\n");
            if remove {
                continue;
            }
            let open_cmd = format!("\"{exe}\" open \"%1\"");
            r += &format!(
                "\r\n[{open_key}]\r\n\"MUIVerb\"=\"Open in flipfile…\"\r\n\"Icon\"=\"{}\"\r\n\r\n[{open_key}\\command]\r\n@=\"{}\"\r\n",
                esc(exe),
                esc(&open_cmd)
            );
            r += &format!(
                "\r\n[{key}]\r\n\"MUIVerb\"=\"Convert to\"\r\n\"SubCommands\"=\"\"\r\n\"Icon\"=\"{}\"\r\n",
                esc(exe)
            );
            let sample = PathBuf::from(format!("x.{ext}"));
            let mut first_format = true;
            for (i, a) in ACTIONS.iter().enumerate().filter(|(_, a)| a.applies_to(&sample)) {
                // Explorer lists subkeys alphabetically: the index keeps our order
                let sub = format!("{key}\\shell\\{i:02}-{}", a.id);
                let separator = !a.quick() && std::mem::take(&mut first_format);
                let cmd = format!("\"{exe}\" {} \"%1\"", a.id);
                r += &format!("\r\n[{sub}]\r\n\"MUIVerb\"=\"{}\"\r\n", esc(a.label));
                if separator {
                    r += "\"CommandFlags\"=dword:00000020\r\n"; // ECF_SEPARATORBEFORE
                }
                r += &format!("\r\n[{sub}\\command]\r\n@=\"{}\"\r\n", esc(&cmd));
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
         \"Publisher\"=\"tinywinapps\"\r\n\
         \"DisplayIcon\"=\"{}\"\r\n\
         \"InstallLocation\"=\"{}\"\r\n\
         \"UninstallString\"=\"{}\"\r\n\
         \"URLInfoAbout\"=\"https://github.com/tinywinapps/flipfile\"\r\n\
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

/// First ffmpeg that runs: next to flipfile.exe (portable), PATH, then the places package managers
/// put it. Those matter because Explorer keeps the PATH it had at sign-in, so a fresh
/// `winget install` isn't on the PATH we inherit.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(dir.join("ffmpeg.exe"));
    }
    candidates.push(PathBuf::from("ffmpeg"));
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let winget = local.join("Microsoft").join("WinGet");
        candidates.push(winget.join("Links").join("ffmpeg.exe"));
        candidates.extend(winget_ffmpeg_bins(&winget.join("Packages")));
    }
    if let Some(home) = env::var_os("USERPROFILE").map(PathBuf::from) {
        candidates.push(home.join("scoop").join("shims").join("ffmpeg.exe"));
    }
    candidates
        .into_iter()
        .filter(|p| p.parent() == Some(Path::new("")) || p.is_file())
        .find(|p| runs(p, "-version"))
}

fn runs(program: &Path, arg: &str) -> bool {
    crate::hidden(program)
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// `Packages\Gyan.FFmpeg_*\<build>\bin\ffmpeg.exe`
fn winget_ffmpeg_bins(packages: &Path) -> Vec<PathBuf> {
    let subdirs = |p: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    };
    subdirs(packages)
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Gyan.FFmpeg")))
        .flat_map(|pkg| subdirs(&pkg))
        .map(|build| build.join("bin").join("ffmpeg.exe"))
        .filter(|p| p.is_file())
        .collect()
}

const INSTALL_FFMPEG: i32 = 110;

/// winget running in the background, watched by the progress dialog.
struct Winget {
    child: std::sync::Mutex<std::process::Child>,
}

impl ui::Task for Winget {
    fn percent(&self) -> Option<u32> {
        None
    }
    fn is_finished(&self) -> bool {
        !matches!(self.child.lock().unwrap().try_wait(), Ok(None))
    }
    fn cancel(&self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

/// Offer to install ffmpeg with winget. Returns its path once it can be used.
pub fn offer_ffmpeg() -> Option<PathBuf> {
    const NEEDS: &str = "flipfile needs ffmpeg";
    let winget = Path::new("winget");
    if !runs(winget, "--version") {
        ui::message(
            ui::Icon::App,
            NEEDS,
            "ffmpeg is the free, open-source engine that does the converting.\n\n\
             Download it from https://www.gyan.dev/ffmpeg/builds/ and put ffmpeg.exe in the flipfile folder \
             (%LOCALAPPDATA%\\Programs\\flipfile).",
            None,
        );
        return None;
    }
    let choice = ui::choose(
        NEEDS,
        "ffmpeg is the free, open-source engine that does the converting. \
         flipfile can install it for you with Windows Package Manager.",
        &[(INSTALL_FFMPEG, "Install ffmpeg\nFree, about 100 MB download")],
    );
    if choice != INSTALL_FFMPEG {
        return None;
    }
    let child = crate::hidden(winget)
        .args(["install", "--id", "Gyan.FFmpeg", "--exact", "--silent"])
        .args(["--accept-source-agreements", "--accept-package-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let task = match child {
        Ok(child) => Winget { child: std::sync::Mutex::new(child) },
        Err(e) => {
            ui::message(ui::Icon::Error, "Couldn't start Windows Package Manager", &e.to_string(), None);
            return None;
        }
    };
    ui::progress("Installing ffmpeg", "Downloading and installing. This can take a few minutes.", &task);
    let status = task.child.lock().unwrap().wait();
    if let Some(ffmpeg) = find_ffmpeg() {
        return Some(ffmpeg);
    }
    let cancelled = status.as_ref().is_ok_and(|s| s.code() == Some(1)); // TerminateProcess exit code
    if !cancelled {
        let code = status.map(|s| format!("{:#x}", s.code().unwrap_or(-1) as u32)).unwrap_or_else(|e| e.to_string());
        ui::message(
            ui::Icon::Error,
            "ffmpeg couldn't be installed",
            "Windows Package Manager reported a problem. Try again later, or open a terminal and run:\n\
             winget install Gyan.FFmpeg",
            Some(&format!("winget exit code: {code}")),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_reg_escapes_paths_orders_actions_and_skips_same_format() {
        let r = menu_reg(r"C:\Tools\flipfile.exe", false);
        assert!(r.contains(r#"@="\"C:\\Tools\\flipfile.exe\" mp3 \"%1\"""#));
        assert!(r.contains(r#"@="\"C:\\Tools\\flipfile.exe\" small \"%1\"""#));
        assert!(!r.contains(r"\.mp3\shell\FlipFile\shell\15-mp3]"), "mp3 -> mp3 offered");
        assert!(r.contains(r"\.mp4\shell\FlipFile\shell\00-small]"));
        assert!(r.contains(r"\.mp4\shell\FlipFile\shell\15-mp3]"));
        assert!(r.contains(r#""MUIVerb"="Remove location & camera info""#));
        assert!(r.contains(r#"@="\"C:\\Tools\\flipfile.exe\" open \"%1\"""#));
        // the separator sits on the first format, once per extension
        let mp4_menu = r.split(r"[HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.mkv\shell\FlipFile]").next().unwrap();
        assert_eq!(mp4_menu.matches("CommandFlags").count(), 1);
        let del = menu_reg("", true);
        assert!(del.contains(r"[-HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.png\shell\FlipFile]"));
        assert!(del.contains(r"[-HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\.png\shell\FlipFileOpen]"));
        assert!(!del.contains("MUIVerb"));
    }

    #[test]
    fn finds_ffmpeg_inside_winget_package_folders() {
        let root = env::temp_dir().join(format!("flipfile-test-winget-{}", std::process::id()));
        let bin = root.join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe").join("ffmpeg-8.0-full_build").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(root.join("Other.App_x").join("v1").join("bin")).unwrap();
        std::fs::write(bin.join("ffmpeg.exe"), b"").unwrap();
        std::fs::write(root.join("Other.App_x").join("v1").join("bin").join("ffmpeg.exe"), b"").unwrap();
        assert_eq!(winget_ffmpeg_bins(&root), vec![bin.join("ffmpeg.exe")]);
        assert!(winget_ffmpeg_bins(&root.join("missing")).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn apps_reg_has_uninstall_command_and_hex_size() {
        let r = apps_reg(r"C:\U\flipfile.exe", r"C:\U", 300, false);
        assert!(r.contains(r#""UninstallString"="\"C:\\U\\flipfile.exe\" uninstall""#));
        assert!(r.contains(r#""EstimatedSize"=dword:0000012c"#));
        assert!(apps_reg("", "", 0, true).contains(&format!("[-{APP_KEY}]")));
    }
}
