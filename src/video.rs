use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct VideoInfo {
    pub width: u64,
    pub height: u64,
    pub duration_seconds: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DitherMode {
    Sierra,
    Bayer,
    FloydSteinberg,
    None,
}

impl DitherMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sierra => "Sierra (smooth)",
            Self::Bayer => "Bayer (patterned)",
            Self::FloydSteinberg => "Floyd–Steinberg",
            Self::None => "None (no dithering)",
        }
    }

    fn ffmpeg_value(self) -> &'static str {
        match self {
            Self::Sierra => "sierra2_4a",
            Self::Bayer => "bayer",
            Self::FloydSteinberg => "floyd_steinberg",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ConversionOptions {
    pub start_seconds: f64,
    pub duration_seconds: f64,
    pub fps: u32,
    pub width: u32,
    pub dither_mode: DitherMode,
    pub loop_forever: bool,
}

#[derive(Debug, Clone)]
pub struct ConversionRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub options: ConversionOptions,
}

#[derive(Debug)]
pub enum ConversionEvent {
    Progress(f32),
    Finished(Result<(), String>),
}

pub fn find_tool(name: &str) -> Result<PathBuf, String> {
    let output = Command::new(name)
        .arg("-version")
        .output()
        .map_err(|error| format!("{name} could not be started: {error}"))?;

    if output.status.success() {
        Ok(PathBuf::from(name))
    } else {
        Err(format!("{name} returned an unsuccessful status."))
    }
}

pub fn probe_video(path: &Path) -> Result<VideoInfo, String> {
    if !path.is_file() {
        return Err("The selected video file does not exist or is not a file.".to_owned());
    }

    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|error| format!("Could not start FFprobe: {error}"))?;

    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if message.is_empty() {
            "FFprobe could not read this video.".to_owned()
        } else {
            message
        });
    }

    let data: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not read FFprobe output: {error}"))?;

    let stream = data["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or_else(|| "No video stream was found in this file.".to_owned())?;

    let width = stream["width"]
        .as_u64()
        .filter(|value| *value > 0)
        .ok_or_else(|| "FFprobe did not report a valid video width.".to_owned())?;
    let height = stream["height"]
        .as_u64()
        .filter(|value| *value > 0)
        .ok_or_else(|| "FFprobe did not report a valid video height.".to_owned())?;
    let duration_seconds = data["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .ok_or_else(|| "FFprobe did not report the video duration.".to_owned())?;

    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Err("The video duration reported by FFprobe is invalid.".to_owned());
    }

    Ok(VideoInfo {
        width,
        height,
        duration_seconds,
    })
}

pub fn validate_trim(
    start_seconds: f64,
    duration_seconds: f64,
    video_duration_seconds: f64,
) -> Result<(), String> {
    if !start_seconds.is_finite()
        || !duration_seconds.is_finite()
        || !video_duration_seconds.is_finite()
    {
        return Err("Trim values must be valid finite numbers.".to_owned());
    }

    if start_seconds < 0.0 {
        return Err("Start time cannot be negative.".to_owned());
    }

    if duration_seconds <= 0.0 {
        return Err("Duration must be greater than zero.".to_owned());
    }

    if video_duration_seconds <= 0.0 {
        return Err("The source video has an invalid duration.".to_owned());
    }

    if start_seconds >= video_duration_seconds {
        return Err(format!(
            "Start time must be before the end of the video ({video_duration_seconds:.2} seconds)."
        ));
    }

    let end_seconds = start_seconds + duration_seconds;
    if !end_seconds.is_finite() || end_seconds > video_duration_seconds {
        return Err(format!(
            "The selected clip ends at {end_seconds:.2} seconds, beyond the video duration of {video_duration_seconds:.2} seconds."
        ));
    }

    Ok(())
}

pub fn validate_output_path(input: &Path, output: &Path) -> Result<(), String> {
    if output.as_os_str().is_empty() {
        return Err("Choose an output location before exporting.".to_owned());
    }

    if output
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("gif"))
        != Some(true)
    {
        return Err("The output file must use the .gif extension.".to_owned());
    }

    if input == output {
        return Err("The output file cannot be the source video.".to_owned());
    }

    if output.exists() {
        return Err(
            "That GIF already exists. Choose another filename to avoid overwriting it.".to_owned(),
        );
    }

    Ok(())
}

pub fn build_filter(fps: u32, width: u32, dither_mode: DitherMode) -> String {
    format!(
        "[0:v]fps={fps},scale={width}:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither={}",
        dither_mode.ffmpeg_value()
    )
}

pub fn convert_to_gif(
    request: ConversionRequest,
    cancel: Receiver<()>,
    events: Sender<ConversionEvent>,
) -> Result<(), String> {
    let ConversionRequest {
        input,
        output,
        options,
    } = request;
    let ConversionOptions {
        start_seconds,
        duration_seconds,
        fps,
        width,
        dither_mode,
        loop_forever,
    } = options;

    if !start_seconds.is_finite()
        || !duration_seconds.is_finite()
        || start_seconds < 0.0
        || duration_seconds <= 0.0
    {
        return Err("Enter a valid start time and a duration greater than zero.".to_owned());
    }

    if !(1..=60).contains(&fps) {
        return Err("Frame rate must be between 1 and 60 FPS.".to_owned());
    }

    if !(64..=1920).contains(&width) {
        return Err("Output width must be between 64 and 1920 pixels.".to_owned());
    }

    validate_output_path(&input, &output)?;

    let start = start_seconds.to_string();
    let duration = duration_seconds.to_string();
    let filter = build_filter(fps, width, dither_mode);
    let loop_value = if loop_forever { "0" } else { "-1" };

    let mut child = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostats",
            "-progress",
            "pipe:1",
            "-n",
            "-ss",
            &start,
            "-t",
            &duration,
            "-i",
        ])
        .arg(&input)
        .args(["-filter_complex", &filter, "-loop", loop_value])
        .arg(&output)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start FFmpeg: {error}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not read FFmpeg progress.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Could not read FFmpeg errors.".to_owned())?;

    let (progress_sender, progress_receiver) = std::sync::mpsc::channel::<u64>();
    let progress_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Some(value) = line.strip_prefix("out_time_ms=") else {
                continue;
            };
            let Ok(microseconds) = value.parse::<u64>() else {
                continue;
            };
            let _ = progress_sender.send(microseconds);
        }
    });

    let stderr_reader = thread::spawn(move || {
        let mut message = String::new();
        let mut reader = BufReader::new(stderr);
        let _ = reader.read_to_string(&mut message);
        message
    });

    let mut cancelled = false;
    let status = loop {
        match cancel.recv_timeout(Duration::from_millis(100)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                cancelled = true;
                let _ = child.kill();
                break child
                    .wait()
                    .map_err(|error| format!("Could not stop FFmpeg: {error}"))?;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        while let Ok(microseconds) = progress_receiver.try_recv() {
            let progress =
                (microseconds as f64 / (duration_seconds * 1_000_000.0)).clamp(0.0, 1.0) as f32;
            let _ = events.send(ConversionEvent::Progress(progress));
        }

        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("Could not check FFmpeg: {error}"))?
        {
            break status;
        }
    };

    let _ = progress_reader.join();
    let error_message = stderr_reader.join().unwrap_or_default();

    if cancelled {
        let _ = std::fs::remove_file(&output);
        return Err("Conversion cancelled.".to_owned());
    }

    if status.success() {
        let _ = events.send(ConversionEvent::Progress(1.0));
        Ok(())
    } else {
        let _ = std::fs::remove_file(&output);
        let message = error_message.trim().to_owned();
        Err(if message.is_empty() {
            "FFmpeg could not create the GIF.".to_owned()
        } else {
            message
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{build_filter, validate_output_path, validate_trim, DitherMode};
    use std::path::Path;

    #[test]
    fn filter_uses_requested_fps_width_and_default_dither() {
        let filter = build_filter(24, 640, DitherMode::Sierra);
        assert!(filter.contains("fps=24"));
        assert!(filter.contains("scale=640:-1:flags=lanczos"));
        assert!(filter.contains("palettegen"));
        assert!(filter.contains("paletteuse=dither=sierra2_4a"));
    }

    #[test]
    fn each_dither_mode_maps_to_a_supported_ffmpeg_value() {
        assert!(build_filter(15, 720, DitherMode::Sierra).ends_with("dither=sierra2_4a"));
        assert!(build_filter(15, 720, DitherMode::Bayer).ends_with("dither=bayer"));
        assert!(
            build_filter(15, 720, DitherMode::FloydSteinberg).ends_with("dither=floyd_steinberg")
        );
        assert!(build_filter(15, 720, DitherMode::None).ends_with("dither=none"));
    }

    #[test]
    fn trim_accepts_a_clip_inside_video_bounds() {
        assert!(validate_trim(2.0, 5.0, 10.0).is_ok());
    }

    #[test]
    fn trim_rejects_negative_start_and_zero_duration() {
        assert!(validate_trim(-1.0, 2.0, 10.0).is_err());
        assert!(validate_trim(1.0, 0.0, 10.0).is_err());
    }

    #[test]
    fn trim_rejects_a_clip_that_exceeds_video_duration() {
        assert!(validate_trim(8.0, 3.0, 10.0).is_err());
    }

    #[test]
    fn trim_rejects_non_finite_values_and_invalid_video_duration() {
        assert!(validate_trim(f64::NAN, 1.0, 10.0).is_err());
        assert!(validate_trim(0.0, 1.0, f64::INFINITY).is_err());
        assert!(validate_trim(0.0, 1.0, 0.0).is_err());
    }

    #[test]
    fn output_requires_a_gif_extension() {
        assert!(validate_output_path(Path::new("clip.mp4"), Path::new("result.png")).is_err());
    }

    #[test]
    fn output_rejects_the_source_path() {
        assert!(validate_output_path(Path::new("clip.gif"), Path::new("clip.gif")).is_err());
    }
}
