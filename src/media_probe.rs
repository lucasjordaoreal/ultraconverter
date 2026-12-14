use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaInfo {
    pub path: PathBuf,
    pub container: String,
    pub size_bytes: u64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub resolution: Option<(u32, u32)>,
    pub duration_seconds: Option<f64>,
    pub video_streams: usize,
    pub audio_streams: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("O arquivo não foi encontrado.")]
    MissingFile,
    #[error("Não foi possível ler os detalhes do arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "native-ffmpeg")]
    #[error("Não foi possível analisar o contêiner: {0}")]
    Ffmpeg(String),
    #[error(
        "Análise nativa indisponível. Compile com o recurso native-ffmpeg e instale as bibliotecas FFmpeg."
    )]
    NativeUnavailable,
}

/// Reads container and stream metadata through libavformat (never through FFmpeg CLI).
pub fn inspect(path: &Path) -> Result<MediaInfo, ProbeError> {
    if !path.is_file() {
        return Err(ProbeError::MissingFile);
    }
    #[cfg(not(feature = "native-ffmpeg"))]
    {
        let _ = path;
        return Err(ProbeError::NativeUnavailable);
    }
    #[cfg(feature = "native-ffmpeg")]
    {
        ffmpeg_next::init().map_err(|e| ProbeError::Ffmpeg(e.to_string()))?;
        let input =
            ffmpeg_next::format::input(path).map_err(|e| ProbeError::Ffmpeg(e.to_string()))?;
        let size_bytes = std::fs::metadata(path)?.len();
        let mut video_codec = None;
        let mut audio_codec = None;
        let mut resolution = None;
        let mut video_streams = 0;
        let mut audio_streams = 0;
        for stream in input.streams() {
            let params = stream.parameters();
            match params.medium() {
                ffmpeg_next::media::Type::Video => {
                    video_streams += 1;
                    video_codec.get_or_insert_with(|| params.id().name().to_owned());
                    unsafe {
                        let raw = params.as_ptr();
                        if (*raw).width > 0 && (*raw).height > 0 {
                            resolution.get_or_insert(((*raw).width as u32, (*raw).height as u32));
                        }
                    }
                }
                ffmpeg_next::media::Type::Audio => {
                    audio_streams += 1;
                    audio_codec.get_or_insert_with(|| params.id().name().to_owned());
                }
                _ => {}
            }
        }
        let duration = input.duration();
        Ok(MediaInfo {
            path: path.to_owned(),
            container: input
                .format()
                .name()
                .split(',')
                .next()
                .unwrap_or("desconhecido")
                .to_owned(),
            size_bytes,
            video_codec,
            audio_codec,
            resolution,
            duration_seconds: (duration > 0)
                .then_some(duration as f64 / f64::from(ffmpeg_next::ffi::AV_TIME_BASE)),
            video_streams,
            audio_streams,
        })
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

pub fn format_duration(seconds: Option<f64>) -> String {
    seconds
        .map(|s| {
            let s = s as u64;
            format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
        })
        .unwrap_or_else(|| "—".into())
}
