//! What flipfile can do to a file: quick actions (named after the goal) and plain format changes.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Gif,
    Audio,
    Image,
}

use Kind::*;

/// File extensions per kind. Each extension appears once.
pub const KINDS: &[(Kind, &[&str])] = &[
    (Video, &["mp4", "mkv", "mov", "avi", "webm", "wmv", "flv", "m4v", "3gp"]),
    (Gif, &["gif"]),
    (Audio, &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"]),
    (Image, &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"]),
];

pub fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = ext_of(path);
    KINDS.iter().find(|(_, exts)| exts.contains(&ext.as_str())).map(|(k, _)| *k)
}

/// Output extension.
pub enum Out {
    Ext(&'static str),
    /// Keep the input's extension (resize, rotate, clean up...).
    Same,
}

pub enum Args {
    Fixed(&'static [&'static str]),
    /// Bitrate computed from the duration so the result lands under 25 MB.
    FitUnder25Mb,
}

pub struct Action {
    /// CLI name and registry key part. Unique per kind.
    pub id: &'static str,
    pub label: &'static str,
    /// One line under the label; empty for plain formats.
    pub hint: &'static str,
    pub kinds: &'static [Kind],
    pub out: Out,
    /// Added to the file name, e.g. " (small)". Plain formats add nothing.
    pub suffix: &'static str,
    pub args: Args,
}

impl Action {
    pub fn quick(&self) -> bool {
        !self.hint.is_empty()
    }

    pub fn out_ext(&self, input: &Path) -> String {
        match self.out {
            Out::Ext(e) => e.to_string(),
            Out::Same => ext_of(input),
        }
    }

    /// Plain format changes to the format the file already has are pointless.
    pub fn applies_to(&self, input: &Path) -> bool {
        let Some(kind) = kind_of(input) else { return false };
        self.kinds.contains(&kind) && (self.quick() || self.out_ext(input) != ext_of(input))
    }
}

const MP4: &[&str] = &[
    "-c:v", "libx264", "-crf", "23", "-preset", "medium", "-pix_fmt", "yuv420p",
    // x264 needs even dimensions
    "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2",
    "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart",
];

const fn quick(
    id: &'static str, label: &'static str, hint: &'static str,
    kinds: &'static [Kind], out: Out, suffix: &'static str, args: &'static [&'static str],
) -> Action {
    Action { id, label, hint, kinds, out, suffix, args: Args::Fixed(args) }
}

const fn format(id: &'static str, label: &'static str, kinds: &'static [Kind], args: &'static [&'static str]) -> Action {
    Action { id, label, hint: "", kinds, out: Out::Ext(id), suffix: "", args: Args::Fixed(args) }
}

/// Quick actions first; the menu and panel keep this order.
pub const ACTIONS: &[Action] = &[
    // video
    Action {
        id: "small", label: "Smaller for sharing", hint: "Under 25 MB for WhatsApp, Discord and email",
        kinds: &[Video], out: Out::Ext("mp4"), suffix: " (small)", args: Args::FitUnder25Mb,
    },
    quick("mute", "Remove sound", "Keeps the picture as is, instant", &[Video], Out::Same, " (muted)",
        &["-map", "0:v", "-c", "copy", "-an"]),
    quick("rotate", "Rotate right", "Turn it 90° clockwise", &[Video], Out::Ext("mp4"), " (rotated)",
        &["-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", "-vf", "transpose=1,scale=trunc(iw/2)*2:trunc(ih/2)*2",
          "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]),
    quick("still", "Save a still", "The best-looking frame as a picture", &[Video, Gif], Out::Ext("png"), " (still)",
        &["-vf", "thumbnail", "-frames:v", "1"]),
    // audio
    quick("level", "Even out volume", "Same loudness from start to end", &[Audio], Out::Same, " (leveled)",
        &["-vn", "-af", "loudnorm=I=-16:TP=-1.5:LRA=11", "-ar", "48000"]),
    quick("denoise", "Reduce background noise", "Cleaner voice notes and recordings", &[Audio], Out::Same, " (clean)",
        &["-vn", "-af", "afftdn=nf=-25"]),
    // image
    quick("small", "Smaller for email", "JPG, at most 1600 px, hidden data removed", &[Image], Out::Ext("jpg"), " (small)",
        &["-frames:v", "1", "-vf", "scale='min(1600,iw)':'min(1600,ih)':force_original_aspect_ratio=decrease",
          "-q:v", "5", "-map_metadata", "-1"]),
    quick("half", "Half size", "Same format, half the width and height", &[Image], Out::Same, " (half)",
        &["-frames:v", "1", "-vf", "scale=trunc(iw/2):trunc(ih/2)", "-q:v", "2"]),
    quick("fit1920", "Fit 1920 px", "For screens and slides, never upscales", &[Image], Out::Same, " (1920)",
        &["-frames:v", "1", "-vf", "scale='min(1920,iw)':'min(1920,ih)':force_original_aspect_ratio=decrease", "-q:v", "2"]),
    quick("clean", "Remove location & camera info", "Strip hidden photo data before sharing", &[Image], Out::Same, " (clean)",
        &["-frames:v", "1", "-map_metadata", "-1", "-q:v", "2"]),
    quick("rotate", "Rotate right", "Turn it 90° clockwise", &[Image], Out::Same, " (rotated)",
        &["-frames:v", "1", "-vf", "transpose=1", "-q:v", "2"]),
    // plain formats
    format("mp4", "MP4", &[Video, Gif], MP4),
    // remux only: fast and lossless
    format("mkv", "MKV", &[Video], &["-c:v", "copy", "-c:a", "copy", "-sn"]),
    format("webm", "WEBM", &[Video, Gif], &["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-pix_fmt", "yuv420p", "-c:a", "libopus"]),
    format("gif", "GIF", &[Video], &[
        "-vf", "fps=12,scale='min(720,iw)':-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
        "-loop", "0",
    ]),
    format("mp3", "MP3", &[Video, Audio], &["-vn", "-c:a", "libmp3lame", "-q:a", "2"]),
    format("wav", "WAV", &[Video, Audio], &["-vn"]),
    format("flac", "FLAC", &[Audio], &["-vn"]),
    format("m4a", "M4A", &[Audio], &["-vn", "-c:a", "aac", "-b:a", "192k"]),
    format("ogg", "OGG", &[Audio], &["-vn", "-c:a", "libvorbis", "-q:a", "5"]),
    format("png", "PNG", &[Gif, Image], &["-frames:v", "1"]),
    format("jpg", "JPG", &[Image], &["-frames:v", "1", "-q:v", "2"]),
    format("webp", "WEBP", &[Image], &["-frames:v", "1", "-c:v", "libwebp", "-quality", "85"]),
    format("bmp", "BMP", &[Image], &["-frames:v", "1"]),
    format("ico", "ICO", &[Image], &[
        "-frames:v", "1",
        "-vf", "scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease",
    ]),
];

/// The action called `id` for this file's kind.
pub fn find(id: &str, input: &Path) -> Option<&'static Action> {
    let kind = kind_of(input)?;
    ACTIONS.iter().find(|a| a.id == id && a.kinds.contains(&kind))
}

pub fn is_known(id: &str) -> bool {
    ACTIONS.iter().any(|a| a.id == id)
}

/// ffmpeg output options for a 25 MB target, given the input duration (if known).
pub fn fit_under_25mb(duration_s: Option<f64>) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let mut args = vec![s("-c:v"), s("libx264"), s("-preset"), s("medium"), s("-pix_fmt"), s("yuv420p")];
    let audio_k = 96;
    match duration_s.filter(|d| *d > 0.0) {
        Some(d) => {
            // 25 MB with a 10% safety margin, minus audio
            let total_k = 25_000_000.0 * 8.0 * 0.9 / d / 1000.0;
            let video_k = ((total_k as i64) - audio_k).clamp(150, 4000);
            let width = if video_k < 600 { 854 } else { 1280 };
            args.extend([
                s("-b:v"), format!("{video_k}k"), s("-maxrate"), format!("{video_k}k"),
                s("-bufsize"), format!("{}k", video_k * 2),
                s("-vf"), format!("scale='min({width},iw)':-2"),
            ]);
        }
        None => args.extend([s("-crf"), s("28"), s("-vf"), s("scale='min(1280,iw)':-2")]),
    }
    args.extend([s("-c:a"), s("aac"), s("-b:a"), format!("{audio_k}k"), s("-movflags"), s("+faststart")]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_belong_to_one_kind() {
        let mut all: Vec<_> = KINDS.iter().flat_map(|(_, e)| e.iter()).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn ids_are_unique_per_kind_and_every_kind_has_quick_actions() {
        for (kind, _) in KINDS {
            let mut ids: Vec<_> = ACTIONS.iter().filter(|a| a.kinds.contains(kind)).map(|a| a.id).collect();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{kind:?}");
            assert!(ACTIONS.iter().any(|a| a.quick() && a.kinds.contains(kind)), "{kind:?}");
        }
    }

    #[test]
    fn lookup_depends_on_the_file_kind() {
        let video = find("small", Path::new("a.MOV")).unwrap();
        let image = find("small", Path::new("a.png")).unwrap();
        assert_eq!(video.out_ext(Path::new("a.MOV")), "mp4");
        assert_eq!(image.out_ext(Path::new("a.png")), "jpg");
        assert!(find("mute", Path::new("a.png")).is_none());
        assert!(find("mp4", Path::new("notes.txt")).is_none());
        assert_eq!(find("half", Path::new("x.webp")).unwrap().out_ext(Path::new("x.webp")), "webp");
    }

    #[test]
    fn same_format_conversions_are_hidden() {
        let mp4 = find("mp4", Path::new("a.mp4")).unwrap();
        assert!(!mp4.applies_to(Path::new("a.mp4")));
        assert!(mp4.applies_to(Path::new("a.mov")));
        assert!(find("mute", Path::new("a.mp4")).unwrap().applies_to(Path::new("a.mp4")));
    }

    #[test]
    fn size_target_scales_with_duration() {
        let short = fit_under_25mb(Some(30.0));
        assert!(short.contains(&"4000k".to_string()), "{short:?}"); // capped
        let ten_min = fit_under_25mb(Some(600.0));
        assert!(ten_min.contains(&"204k".to_string()), "{ten_min:?}"); // 300k total - 96k audio
        assert!(ten_min.iter().any(|a| a.contains("854")));
        assert!(fit_under_25mb(None).contains(&"28".to_string()));
    }
}
