//! Output naming, and running ffmpeg for an action with progress and cancel.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

use crate::actions::{self, Action, Args};

/// `dir/name<tag>.ext`, or `dir/name<tag> (1).ext`, `(2)`... if taken.
pub fn free_output_path(input: &Path, tag: &str, ext: &str) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new(""));
    let stem = input.file_stem().unwrap_or_default();
    let name = |n: String| {
        let mut name = stem.to_os_string();
        name.push(format!("{tag}{n}.{ext}"));
        dir.join(name)
    };
    let mut path = name(String::new());
    let mut i = 1;
    while path.exists() {
        path = name(format!(" ({i})"));
        i += 1;
    }
    path
}

/// Shared state of one running conversion: read by the UI thread, written by the worker.
#[derive(Default)]
pub struct Job {
    duration_us: AtomicU64,
    done_us: AtomicU64,
    cancelled: AtomicBool,
    finished: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Job {
    /// 0..=100 once ffmpeg has reported the input duration.
    pub fn percent(&self) -> Option<u32> {
        let total = self.duration_us.load(SeqCst);
        (total > 0).then(|| (self.done_us.load(SeqCst).saturating_mul(100) / total).min(100) as u32)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(SeqCst)
    }
}

#[derive(Debug)]
pub enum Error {
    NotFound,
    Cancelled,
    Start(String),
    /// ffmpeg ran and failed; holds its last log lines.
    Ffmpeg(String),
}

impl Error {
    pub fn explain(&self) -> String {
        match self {
            Error::NotFound => "The file was moved or deleted.".into(),
            Error::Cancelled => "Cancelled.".into(),
            Error::Start(e) => format!("flipfile couldn't start ffmpeg: {e}"),
            Error::Ffmpeg(_) => "ffmpeg couldn't convert this file. It may be damaged, protected, \
                                 or not a format ffmpeg understands."
                .into(),
        }
    }

    pub fn log(&self) -> Option<&str> {
        match self {
            Error::Ffmpeg(log) => Some(log),
            _ => None,
        }
    }
}

/// Apply `action` to `input`, writing next to it. Blocks until done; `job` reports progress and
/// allows cancel. On failure or cancel, the partial output is removed.
pub fn run(ffmpeg: &Path, input: &Path, action: &Action, job: &Job) -> Result<PathBuf, Error> {
    let result = run_inner(ffmpeg, input, action, job);
    job.finished.store(true, SeqCst);
    result
}

fn run_inner(ffmpeg: &Path, input: &Path, action: &Action, job: &Job) -> Result<PathBuf, Error> {
    if !input.is_file() {
        return Err(Error::NotFound);
    }
    let args: Vec<String> = match action.args {
        Args::Fixed(a) => a.iter().map(|s| s.to_string()).collect(),
        Args::FitUnder25Mb => actions::fit_under_25mb(probe_duration(ffmpeg, input)),
    };
    let out = free_output_path(input, action.suffix, &action.out_ext(input));
    let mut child = crate::hidden(ffmpeg)
        .args(["-hide_banner", "-nostdin", "-n", "-nostats", "-progress", "pipe:1", "-i"])
        .arg(input)
        .args(&args)
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Start(e.to_string()))?;
    let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    *job.child.lock().unwrap() = Some(child);
    if job.cancelled.load(SeqCst) {
        job.cancel(); // cancel arrived before the child existed
    }

    let log = std::thread::scope(|s| {
        let tail = s.spawn(|| {
            let mut tail = VecDeque::with_capacity(12);
            each_line(stderr, |line| {
                if job.duration_us.load(SeqCst) == 0 {
                    if let Some(us) = parse_duration(line) {
                        job.duration_us.store(us, SeqCst);
                    }
                }
                if tail.len() == 12 {
                    tail.pop_front();
                }
                tail.push_back(line.trim_end().to_string());
            });
            Vec::from(tail).join("\n")
        });
        each_line(stdout, |line| {
            if let Some(us) = line.trim().strip_prefix("out_time_us=").and_then(|v| v.parse().ok()) {
                job.done_us.store(us, SeqCst);
            }
        });
        tail.join().unwrap_or_default()
    });

    let mut child = job.child.lock().unwrap().take().expect("child set above");
    let ok = child.wait().is_ok_and(|s| s.success());
    if ok && !job.cancelled.load(SeqCst) {
        return Ok(out);
    }
    // `out` was free before we started, so this only removes our own partial file
    let _ = std::fs::remove_file(&out);
    Err(if job.cancelled.load(SeqCst) { Error::Cancelled } else { Error::Ffmpeg(log) })
}

/// Input duration in seconds, from ffmpeg's header dump (`ffmpeg -i file` with no output).
fn probe_duration(ffmpeg: &Path, input: &Path) -> Option<f64> {
    let out = crate::hidden(ffmpeg).args(["-hide_banner", "-nostdin", "-i"]).arg(input).output().ok()?;
    String::from_utf8_lossy(&out.stderr).lines().find_map(parse_duration).map(|us| us as f64 / 1e6)
}

/// Read lines without stopping on invalid UTF-8: a stalled reader would block ffmpeg on a full pipe.
fn each_line(r: impl Read, mut f: impl FnMut(&str)) {
    let mut r = BufReader::new(r);
    let mut buf = Vec::new();
    while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
        f(&String::from_utf8_lossy(&buf));
        buf.clear();
    }
}

/// `  Duration: 00:01:02.50, start: ...` -> microseconds. `N/A` -> None.
fn parse_duration(line: &str) -> Option<u64> {
    let hms = line.trim_start().strip_prefix("Duration: ")?.split(',').next()?;
    let mut parts = hms.split(':');
    let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
    let secs = h.parse::<f64>().ok()? * 3600.0 + m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?;
    (secs > 0.0).then(|| (secs * 1e6) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn output_path_never_reuses_existing_file() {
        let dir = temp_dir("names");
        let input = dir.join("clip.mp4");
        assert_eq!(free_output_path(&input, "", "mp3"), dir.join("clip.mp3"));
        std::fs::write(dir.join("clip.mp3"), b"").unwrap();
        assert_eq!(free_output_path(&input, "", "mp3"), dir.join("clip (1).mp3"));
        std::fs::write(dir.join("clip (1).mp3"), b"").unwrap();
        assert_eq!(free_output_path(&input, "", "mp3"), dir.join("clip (2).mp3"));
        assert_eq!(free_output_path(&input, " (small)", "mp4"), dir.join("clip (small).mp4"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_ffmpeg_duration_lines() {
        assert_eq!(parse_duration("  Duration: 00:01:02.50, start: 0.000000, bitrate: 1 kb/s"), Some(62_500_000));
        assert_eq!(parse_duration("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(parse_duration("Stream #0:0: Video: png"), None);
    }

    #[test]
    fn converts_with_progress_and_cancels_cleanly() {
        let Some(ffmpeg) = crate::setup::find_ffmpeg() else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        let dir = temp_dir("run");
        let input = dir.join("in.mkv");
        let made = crate::hidden(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=640x480:rate=30:duration=20"])
            .args(["-f", "lavfi", "-i", "sine=duration=20", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
            .arg(&input)
            .status()
            .unwrap();
        assert!(made.success());

        let job = Job::default();
        let mp3 = actions::find("mp3", &input).unwrap();
        let out = run(&ffmpeg, &input, mp3, &job).unwrap();
        assert!(out.is_file());
        assert!(job.percent().unwrap() >= 95, "{:?}", job.percent());

        let job = Job::default();
        let err = std::thread::scope(|s| {
            let webm = actions::find("webm", &input).unwrap();
            let h = s.spawn(|| run(&ffmpeg, &input, webm, &job));
            std::thread::sleep(Duration::from_millis(800));
            job.cancel();
            h.join().unwrap()
        });
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
        assert!(!dir.join("in.webm").exists(), "partial output left behind");

        let missing = run(&ffmpeg, &dir.join("nope.mp4"), mp3, &Job::default());
        assert!(matches!(missing, Err(Error::NotFound)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_action_runs_on_a_real_file_of_each_kind() {
        let Some(ffmpeg) = crate::setup::find_ffmpeg() else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        let dir = temp_dir("actions");
        let make = |name: &str, args: &[&str]| {
            let path = dir.join(name);
            let ok = crate::hidden(&ffmpeg).args(["-v", "error"]).args(args).arg(&path).status().unwrap();
            assert!(ok.success(), "making {name}");
            path
        };
        let samples = [
            make("clip.mov", &["-f", "lavfi", "-i", "testsrc=size=320x240:rate=24:duration=2", "-f", "lavfi",
                               "-i", "sine=duration=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]),
            make("anim.gif", &["-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=1"]),
            make("voice.wav", &["-f", "lavfi", "-i", "sine=duration=2"]),
            make("photo.jpg", &["-f", "lavfi", "-i", "testsrc=size=640x480", "-frames:v", "1"]),
            make("shot.png", &["-f", "lavfi", "-i", "testsrc=size=300x200", "-frames:v", "1"]),
        ];
        let mut ran = 0;
        for input in &samples {
            for action in actions::ACTIONS.iter().filter(|a| a.applies_to(input)) {
                let out = run(&ffmpeg, input, action, &Job::default())
                    .unwrap_or_else(|e| panic!("{} on {}: {e:?}", action.id, input.display()));
                assert!(std::fs::metadata(&out).unwrap().len() > 0, "{}", out.display());
                ran += 1;
            }
        }
        assert!(ran >= 35, "only {ran} actions ran");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flipfile-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
