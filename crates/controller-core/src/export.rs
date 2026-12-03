//! File formats for export, the same as the drum machine's: WAV in Rust, and FLAC, MP3 and Opus through the hardened ffmpeg runner
//! of weirdnet-media. ffmpeg is found by the caller (`weirdnet_media::ffmpeg::Runner::locate(Some("CONTROLLER_FFMPEG"))`);
//! without it only WAV works, and the error says so.
use std::path::Path;
use weirdnet_media::ffmpeg::{Exec, Input, Job};
use weirdnet_media::waveform::{WavFormat, Waveform};

/// A file format a mix or a stem can be exported as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    /// 24-bit PCM WAV, written in Rust.
    #[default]
    Wav,
    /// 24-bit FLAC (lossless).
    Flac,
    /// MP3 at about 190 kbit/s (LAME quality 2).
    Mp3,
    /// Opus in an Ogg file at 160 kbit/s.
    Opus,
}

impl ExportFormat {
    /// Every format, in menu order.
    pub const ALL: [ExportFormat; 4] = [ExportFormat::Wav, ExportFormat::Flac, ExportFormat::Mp3, ExportFormat::Opus];

    /// The file extension.
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Wav => "wav",
            ExportFormat::Flac => "flac",
            ExportFormat::Mp3 => "mp3",
            ExportFormat::Opus => "opus",
        }
    }

    /// A name for people.
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Wav => "WAV",
            ExportFormat::Flac => "FLAC",
            ExportFormat::Mp3 => "MP3",
            ExportFormat::Opus => "Opus",
        }
    }

    /// The format a name asks for (`wav`, `flac`, `mp3`, `opus` or `ogg`, any case).
    pub fn from_name(name: &str) -> Option<ExportFormat> {
        match name.to_ascii_lowercase().as_str() {
            "wav" | "wave" => Some(ExportFormat::Wav),
            "flac" => Some(ExportFormat::Flac),
            "mp3" => Some(ExportFormat::Mp3),
            "opus" | "ogg" => Some(ExportFormat::Opus),
            _ => None,
        }
    }

    /// The format a file name asks for by its extension.
    pub fn from_path(path: &Path) -> Option<ExportFormat> {
        ExportFormat::from_name(path.extension()?.to_str()?)
    }

    fn ffmpeg_args(self) -> (&'static [&'static str], &'static str) {
        match self {
            ExportFormat::Wav => (&[], "wav"),
            ExportFormat::Flac => (&["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"], "flac"),
            ExportFormat::Mp3 => (&["-c:a", "libmp3lame", "-q:a", "2"], "mp3"),
            ExportFormat::Opus => (&["-c:a", "libopus", "-b:a", "160k"], "ogg"),
        }
    }
}

/// `wave` as the bytes of a file in `format`. `exec` is needed for every format but WAV. `max_bytes` bounds ffmpeg's output.
pub fn encode(exec: Option<&dyn Exec>, wave: &Waveform, format: ExportFormat, max_bytes: u64) -> Result<Vec<u8>, String> {
    if format == ExportFormat::Wav {
        return Ok(wave.to_wav(WavFormat::Pcm24));
    }
    let exec = exec.ok_or_else(|| {
        format!("{} export needs ffmpeg, which was not found: install it, or set CONTROLLER_FFMPEG to an ffmpeg binary (with ffprobe beside it). WAV works without it", format.label())
    })?;
    let (codec, muxer) = format.ffmpeg_args();
    let job = Job::ffmpeg(Input::bytes(wave.to_wav(WavFormat::Float32)))
        .before_input(["-f", "wav"])
        .args(["-vn", "-map_metadata", "-1"])
        .args(codec.iter().copied())
        .args(["-f", muxer, "pipe:1"])
        .max_output(max_bytes);
    exec.exec(&job).map_err(|e| format!("{} export failed: {e}", format.label()))
}
