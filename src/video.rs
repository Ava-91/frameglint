use std::path::{Path, PathBuf};
use std::process::Command;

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
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }

    let data: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not read FFprobe output: {error}"))?;

    let stream = data["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or_else(|| "No video stream was found in this file.".to_owned())?;

    let width = stream["width"]
        .as_u64()
        .ok_or_else(|| "FFprobe did not report the video width.".to_owned())?;
    let height = stream["height"]
        .as_u64()
        .ok_or_else(|| "FFprobe did not report the video height.".to_owned())?;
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

pub fn build_filter(fps: u32, width: u32, dither_mode: DitherMode) -> String {
    format!(
        "[0:v]fps={fps},scale={width}:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither={}",
        dither_mode.ffmpeg_value()
    )
}

pub fn convert_to_gif(
    input: &Path,
    output: &Path,
    start_seconds: f64,
    duration_seconds: f64,
    fps: u32,
    width: u32,
    dither_mode: DitherMode,
) -> Result<(), String> {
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

    let start = start_seconds.to_string();
    let duration = duration_seconds.to_string();
    let filter = build_filter(fps, width, dither_mode);
    let result = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-ss",
            &start,
            "-t",
            &duration,
            "-i",
        ])
        .arg(input)
        .args(["-filter_complex", &filter, "-loop", "0"])
        .arg(output)
        .output()
        .map_err(|error| format!("Could not start FFmpeg: {error}"))?;

    if result.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        Err(if message.is_empty() {
            "FFmpeg could not create the GIF.".to_owned()
        } else {
            message
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{build_filter, convert_to_gif, validate_trim, DitherMode};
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
    fn conversion_rejects_invalid_trim_values_before_running_ffmpeg() {
        let result = convert_to_gif(
            Path::new("input.mp4"),
            Path::new("output.gif"),
            -1.0,
            2.0,
            15,
            720,
            DitherMode::Sierra,
        );
        assert!(result.is_err());
    }

    #[test]
    fn conversion_rejects_out_of_range_settings() {
        let result = convert_to_gif(
            Path::new("input.mp4"),
            Path::new("output.gif"),
            0.0,
            2.0,
            120,
            720,
            DitherMode::Sierra,
        );
        assert!(result.is_err());
    }
}
