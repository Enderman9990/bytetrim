//! What a file will probably come out as, worked out before encoding it, with
//! the same budget and resolution rules the encoder uses.

use serde::{Deserialize, Serialize};

use crate::options::{Mode, TrimOptions};
use crate::probe::{format_size, Kind};
use crate::video::{auto_cap, scaled_size, split_budget, target_bytes, SHARP_BITS_PER_PIXEL};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub kind: Kind,
    pub size: u64,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    #[serde(default)]
    pub has_audio: bool,
    pub clip_start: Option<f64>,
    pub clip_end: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Estimate {
    /// e.g. "≈ 9.40 MB".
    pub size: String,
    /// The picture's shorter side, or empty.
    pub detail: String,
    /// Why this result would disappoint, if it would.
    pub warning: Option<String>,
}

/// `None` where there is nothing honest to say: pictures, PDFs, quality mode.
pub fn estimate(file: &Facts, opts: &TrimOptions) -> Option<Estimate> {
    if opts.mode != Mode::Target || !matches!(file.kind, Kind::Video | Kind::Audio) {
        return None;
    }
    let total = file.duration.filter(|&d| d > 0.0)?;
    let start = file.clip_start.unwrap_or(0.0).clamp(0.0, total);
    let end = file.clip_end.unwrap_or(total).clamp(0.0, total);
    let duration = end - start;
    if duration < 0.1 {
        return None;
    }
    let cap = target_bytes(opts.target_mb).ok()?;
    let source_kbps = file.size as f64 * 8.0 / 1000.0 / total;
    let part = (file.size as f64 * duration / total) as u64;
    let say = |bytes: u64, detail: String, warning: Option<String>| {
        Some(Estimate {
            size: format!("≈ {}", format_size(bytes)),
            detail,
            warning,
        })
    };
    if part <= cap {
        return say(part, "already fits".into(), None);
    }

    if file.kind == Kind::Audio {
        let budget = cap as f64 * 8.0 * 0.97 / 1000.0 / duration;
        let kbps = f64::from(opts.audio_bitrate?).min(source_kbps).min(budget);
        let warning = (kbps < 64.0).then(|| "The sound will be noticeably worse".to_string());
        return say(
            ((kbps * duration * 125.0) as u64).min(cap),
            format!("{kbps:.0}k"),
            warning,
        );
    }

    let (width, height) = (file.width?, file.height?);
    let audio_wanted = opts.audio_bitrate.filter(|_| file.has_audio);
    let (video, audio) = match split_budget(cap, duration, audio_wanted) {
        Ok(split) => split,
        Err(why) => {
            return Some(Estimate {
                size: "Too small".into(),
                detail: String::new(),
                warning: Some(why),
            })
        }
    };
    let video = video.min(source_kbps as u32).max(10);
    let source_fps = file.fps.filter(|&f| f > 0.0).unwrap_or(30.0);
    let fps = opts
        .fps
        .map_or(source_fps, |f| source_fps.min(f64::from(f)));
    let resolution = match opts.resolution {
        Some(0) => auto_cap(width, height, fps, video),
        chosen => chosen,
    };
    let (w, h) = scaled_size(width, height, resolution);
    let bits = f64::from(video) * 1000.0 / (f64::from(w) * f64::from(h) * fps);
    let warning = (bits < SHARP_BITS_PER_PIXEL || w.min(h) <= 240).then(|| {
        "This will look soft or blocky. Raise the size or cut a shorter part.".to_string()
    });
    let bytes = (f64::from(video + audio) * duration * 125.0 / 0.97) as u64;
    say(bytes.min(cap), format!("{}p", w.min(h)), warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(target_mb: f64) -> TrimOptions {
        serde_json::from_value(serde_json::json!({
            "mode": "target", "targetMb": target_mb, "crf": 23, "encoder": "auto",
            "speed": "balanced", "resolution": 0, "fps": null, "audioBitrate": 128,
            "audioFormat": "auto", "container": "mp4", "imageFormat": "keep",
            "imageQuality": 80, "pdfQuality": 80, "pdfDpi": null, "pdfGrayscale": false,
            "twoPass": true, "stripMetadata": true, "outputDir": null
        }))
        .unwrap()
    }

    fn video(size: u64, duration: f64) -> Facts {
        Facts {
            kind: Kind::Video,
            size,
            duration: Some(duration),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            has_audio: true,
            clip_start: None,
            clip_end: None,
        }
    }

    #[test]
    fn says_what_a_video_will_become() {
        let fits = estimate(&video(5_000_000, 60.0), &options(9.5)).unwrap();
        assert_eq!(fits.detail, "already fits");

        let short = estimate(&video(200_000_000, 30.0), &options(9.5)).unwrap();
        assert!(short.warning.is_none(), "{short:?}");
        assert!(short.size.starts_with('≈'));

        let long = estimate(&video(900_000_000, 1200.0), &options(9.5)).unwrap();
        assert!(long.warning.is_some(), "{long:?}");

        let hopeless = estimate(&video(900_000_000, 36_000.0), &options(1.0)).unwrap();
        assert_eq!(hopeless.size, "Too small");

        // Cutting a short part of the long one makes it fine again.
        let mut cut = video(900_000_000, 1200.0);
        cut.clip_end = Some(30.0);
        assert!(estimate(&cut, &options(9.5)).unwrap().warning.is_none());
    }
}
