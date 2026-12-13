//! flipfile: right-click a file in Explorer, pick "Convert to", get a new file next to it.
#![windows_subsystem = "windows"] // no console window when Explorer launches us

mod actions;
mod convert;
mod panel;
mod setup;
mod ui;

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use actions::Action;
use convert::{Error, Job};

const HELP: &str = "\
flipfile: convert files from the Explorer right-click menu

USAGE
  flipfile install              install for this user and add \"Convert to\" to the right-click menu
  flipfile uninstall            remove the menu, the Settings entry and the installed exe
  flipfile open <file>...       pick an action in the Flip panel
  flipfile <action> <file>...   e.g. flipfile mp3 talk.mp4, flipfile small holiday.mov

ACTIONS
  video   small (under 25 MB), mute, rotate, still, mp4 mkv webm gif mp3 wav
  gif     still, mp4 webm png
  audio   level (even volume), denoise, mp3 wav flac m4a ogg
  image   small (for email), half, fit1920, clean (remove location), rotate, png jpg webp bmp ico

Output goes next to the input, named after the action, e.g. \"holiday (small).mp4\". Existing files are never overwritten.
Needs ffmpeg on PATH or ffmpeg.exe next to flipfile.exe.
";

/// A command that never opens a console window (we are a GUI-subsystem app).
pub fn hidden(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Terminal mode: output already goes somewhere (pipe, file), or we can borrow the parent's console.
/// Explorer starts us with no standard handles and no console, so it gets dialogs instead.
fn attach_terminal() -> bool {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let redirected = !out.is_null() && out != INVALID_HANDLE_VALUE;
    redirected || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
}

fn main() -> ExitCode {
    let terminal = attach_terminal();
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let first = args
        .first()
        .and_then(|a| a.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let result = match first.as_str() {
        // installed and opened from Start: the drop zone. A downloaded copy: setup.
        "" if !terminal && setup::running_installed() => open_panel(Vec::new()),
        "" if !terminal => setup::wizard(),
        "" | "help" | "-h" | "--help" => {
            print!("{HELP}");
            Ok(())
        }
        "-v" | "--version" => {
            println!("flipfile {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "install" | "uninstall" => {
            let done = if first == "install" {
                setup::install()
            } else {
                setup::uninstall()
            };
            done.map(|msg| {
                if terminal {
                    println!("{msg}");
                } else {
                    ui::message(ui::Icon::App, &msg, "", None);
                }
            })
        }
        "open" => open_panel(args[1..].iter().map(PathBuf::from).collect()),
        target => convert_files(target, &args[1..], terminal),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if terminal {
                eprintln!("error: {e}");
            } else {
                ui::message(ui::Icon::Error, "flipfile couldn't do that", &e, None);
            }
            ExitCode::FAILURE
        }
    }
}

fn open_panel(files: Vec<PathBuf>) -> Result<(), String> {
    if panel::hand_off(&files) {
        return Ok(()); // another flipfile is showing the panel (or drop zone) and took our files
    }
    match panel::pick(files) {
        Some((action, files)) => {
            let files: Vec<OsString> = files.into_iter().map(OsString::from).collect();
            convert_files(action.id, &files, false)
        }
        None => Ok(()),
    }
}

fn convert_files(id: &str, files: &[OsString], terminal: bool) -> Result<(), String> {
    if !actions::is_known(id) {
        return Err(format!("Unknown action \"{id}\". Run `flipfile help`."));
    }
    if files.is_empty() {
        return Err("No input files given.".into());
    }
    let ffmpeg = match setup::find_ffmpeg() {
        Some(ffmpeg) => ffmpeg,
        None if terminal => {
            return Err("ffmpeg isn't installed. flipfile uses it (free) to convert files.\n\
                        Install it with \"winget install Gyan.FFmpeg\", or put ffmpeg.exe next to flipfile.exe."
                .into());
        }
        None => match setup::offer_ffmpeg() {
            Some(ffmpeg) => ffmpeg,
            None => return Ok(()), // the dialogs already explained
        },
    };
    let mut failed = 0;
    for (i, file) in files.iter().enumerate() {
        let input = Path::new(file);
        let name = input.file_name().unwrap_or_default().to_string_lossy();
        let Some(action) = actions::find(id, input) else {
            let why = format!("\"{id}\" doesn't work on this kind of file.");
            if terminal {
                eprintln!("fail {}: {why}", input.display());
            } else {
                ui::message(ui::Icon::Error, &format!("Can't do that with {name}"), &why, None);
            }
            failed += 1;
            continue;
        };
        let job = Job::default();
        let result = if terminal {
            convert::run(&ffmpeg, input, action, &job)
        } else {
            let count = if files.len() > 1 { format!(" ({} of {})", i + 1, files.len()) } else { String::new() };
            let heading = match action.quick() {
                true => format!("{}: {name}{count}", action.label),
                false => format!("Converting {name} to {}{count}", action.label),
            };
            with_dialog(&ffmpeg, input, action, &heading, &job)
        };
        match result {
            Ok(out) if terminal => println!("ok   {} -> {}", input.display(), out.display()),
            Ok(_) | Err(Error::Cancelled) => {}
            Err(e) if terminal => {
                eprintln!("fail {}: {}", input.display(), e.explain());
                failed += 1;
            }
            Err(e) => {
                let heading = match action.quick() {
                    true => format!("Couldn't finish \"{}\" for {name}", action.label),
                    false => format!("Couldn't convert {name} to {}", action.label),
                };
                ui::message(ui::Icon::Error, &heading, &e.explain(), e.log());
                failed += 1;
            }
        }
    }
    match failed {
        0 => Ok(()),
        // the dialogs already told the user
        _ if !terminal => Ok(()),
        n => Err(format!("{n} of {} file(s) failed", files.len())),
    }
}

/// Run the job; show a progress dialog only if it takes longer than a blink.
fn with_dialog(
    ffmpeg: &Path,
    input: &Path,
    action: &Action,
    heading: &str,
    job: &Job,
) -> Result<std::path::PathBuf, Error> {
    std::thread::scope(|s| {
        let worker = s.spawn(|| convert::run(ffmpeg, input, action, job));
        let start = Instant::now();
        while !job.is_finished() && start.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !job.is_finished() {
            ui::progress(heading, "Starting…", job);
        }
        worker
            .join()
            .unwrap_or(Err(Error::Start("worker crashed".into())))
    })
}
