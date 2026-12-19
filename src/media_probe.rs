use std::{
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};

use crate::ffmpeg_cli::FfmpegTools;
use crate::util::configure_hidden_console;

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
    #[error("Não foi possível analisar o arquivo com FFprobe: {0}")]
    Ffmpeg(String),
}

#[derive(Deserialize)]
struct ProbeOutput {
    streams: Option<Vec<ProbeStream>>,
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    format_name: Option<String>,
    duration: Option<String>,
}

pub fn inspect(path: &Path) -> Result<MediaInfo, ProbeError> {
    if !path.is_file() {
        return Err(ProbeError::MissingFile);
    }
    let tools = FfmpegTools::discover().map_err(ProbeError::Ffmpeg)?;
    let mut command = Command::new(tools.ffprobe);
    configure_hidden_console(&mut command);
    let output = command
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=format_name,duration:stream=codec_type,codec_name,width,height",
            "-of",
            "json",
        ])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(ProbeError::Ffmpeg(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }

    let probe: ProbeOutput = serde_json::from_slice(&output.stdout)
        .map_err(|error| ProbeError::Ffmpeg(format!("resposta inválida: {error}")))?;
    let streams = probe.streams.unwrap_or_default();
    let video_streams = streams
        .iter()
        .filter(|stream| stream.codec_type.as_deref() == Some("video"))
        .count();
    let audio_streams = streams
        .iter()
        .filter(|stream| stream.codec_type.as_deref() == Some("audio"))
        .count();
    let video = streams
        .iter()
        .find(|stream| stream.codec_type.as_deref() == Some("video"));
    let audio = streams
        .iter()
        .find(|stream| stream.codec_type.as_deref() == Some("audio"));
    let format = probe.format.unwrap_or(ProbeFormat {
        format_name: None,
        duration: None,
    });

    Ok(MediaInfo {
        path: path.to_owned(),
        container: format
            .format_name
            .unwrap_or_else(|| "desconhecido".into())
            .split(',')
            .next()
            .unwrap_or("desconhecido")
            .to_owned(),
        size_bytes: std::fs::metadata(path)?.len(),
        video_codec: video.and_then(|stream| stream.codec_name.clone()),
        audio_codec: audio.and_then(|stream| stream.codec_name.clone()),
        resolution: video.and_then(|stream| Some((stream.width?, stream.height?))),
        duration_seconds: format.duration.and_then(|duration| duration.parse().ok()),
        video_streams,
        audio_streams,
    })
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
