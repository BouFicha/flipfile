//! flipfile: right-click a file in Explorer, pick "Convert to", get a new file next to it.
#![windows_subsystem = "windows"] // no console window when Explorer launches us

mod convert;
mod setup;
mod ui;

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use convert::{Error, Job};

const HELP: &str = "\
flipfile: convert files from the Explorer right-click menu

USAGE
  flipfile install              install for this user and add \"Convert to\" to the right-click menu
  flipfile uninstall            remove the menu, the Settings entry and the installed exe
  flipfile <format> <file>...   convert files, e.g. flipfile mp3 talk.mp4

Output goes next to the input. Existing files are never overwritten.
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

fn convert_files(target: &str, files: &[OsString], terminal: bool) -> Result<(), String> {
    if convert::encode_args(target).is_none() {
        return Err(format!("Unknown format \"{target}\". Run `flipfile help`."));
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
    for file in files {
        let input = Path::new(file);
        let job = Job::default();
        let result = if terminal {
            convert::run(&ffmpeg, input, target, &job)
        } else {
            with_dialog(&ffmpeg, input, target, &job)
        };
        match result {
            Ok(out) if terminal => println!("ok   {} -> {}", input.display(), out.display()),
            Ok(_) | Err(Error::Cancelled) => {}
            Err(e) if terminal => {
                eprintln!("fail {}: {}", input.display(), e.explain());
                failed += 1;
            }
            Err(e) => {
                let name = input.file_name().unwrap_or_default().to_string_lossy();
                let heading = format!("Couldn't convert {name} to {}", target.to_uppercase());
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
    target: &str,
    job: &Job,
) -> Result<std::path::PathBuf, Error> {
    std::thread::scope(|s| {
        let worker = s.spawn(|| convert::run(ffmpeg, input, target, job));
        let start = Instant::now();
        while !job.is_finished() && start.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !job.is_finished() {
            let name = input.file_name().unwrap_or_default().to_string_lossy();
            ui::progress(&format!("Converting {name} to {}", target.to_uppercase()), "Starting…", job);
        }
        worker
            .join()
            .unwrap_or(Err(Error::Start("worker crashed".into())))
    })
}
