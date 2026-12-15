use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{ffmpeg_cli::FfmpegTools, hardware::Acceleration, profiles::OutputProfile};

#[derive(Clone, Debug)]
pub struct ConversionRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub profile: OutputProfile,
    pub acceleration: Acceleration,
    pub advanced: AdvancedOptions,
    pub overwrite: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AdvancedOptions {
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub quality: String,
    pub bitrate: String,
    pub frame_rate: String,
    pub resolution: String,
    pub bit_depth: String,
}

#[derive(Clone, Debug)]
pub struct ConversionResult {
    pub video_encoder: String,
    pub used_cpu_fallback: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ConversionError {
    #[error("Não foi possível iniciar o FFmpeg: {0}")]
    EngineUnavailable(String),
    #[error("O codificador {0} não está disponível nesta instalação do FFmpeg.")]
    EncoderUnavailable(String),
    #[error("A conversão falhou: {0}")]
    Processing(String),
}

pub trait MediaEngine {
    fn convert(&self, request: &ConversionRequest) -> Result<ConversionResult, ConversionError>;
}

pub struct FfmpegEngine;

impl MediaEngine for FfmpegEngine {
    fn convert(&self, request: &ConversionRequest) -> Result<ConversionResult, ConversionError> {
        let tools = FfmpegTools::discover().map_err(ConversionError::EngineUnavailable)?;
        let codec = selected_video_codec(request);
        let cpu_encoder = cpu_encoder(&codec);
        if !tools.encoders.contains(cpu_encoder) {
            return Err(ConversionError::EncoderUnavailable(cpu_encoder.to_owned()));
        }

        let gpu_encoder = gpu_encoder(&tools, &codec);
        let temp_output = temporary_output_path(&request.output);
        let mut used_cpu_fallback = false;

        let result = match request.acceleration {
            Acceleration::Cpu => {
                run_conversion(&tools.ffmpeg, request, &temp_output, cpu_encoder, false)
            }
            Acceleration::Gpu => {
                let encoder = gpu_encoder.ok_or_else(|| {
                    ConversionError::EncoderUnavailable(format!("um encoder GPU para {codec}"))
                })?;
                run_conversion(&tools.ffmpeg, request, &temp_output, encoder, true)
            }
            Acceleration::Automatic => {
                if let Some(encoder) = gpu_encoder {
                    match run_conversion(&tools.ffmpeg, request, &temp_output, encoder, true) {
                        Ok(_) => Ok(encoder),
                        Err(_) => {
                            remove_if_exists(&temp_output);
                            used_cpu_fallback = true;
                            run_conversion(&tools.ffmpeg, request, &temp_output, cpu_encoder, false)
                        }
                    }
                } else {
                    run_conversion(&tools.ffmpeg, request, &temp_output, cpu_encoder, false)
                }
            }
        };

        let encoder = match result {
            Ok(encoder) => encoder,
            Err(error) => {
                remove_if_exists(&temp_output);
                return Err(error);
            }
        };
        if let Err(error) = publish_output(&temp_output, &request.output, request.overwrite) {
            remove_if_exists(&temp_output);
            return Err(ConversionError::Processing(error));
        }
        Ok(ConversionResult {
            video_encoder: encoder.to_owned(),
            used_cpu_fallback,
        })
    }
}

fn selected_video_codec(request: &ConversionRequest) -> String {
    match request.advanced.video_codec.as_str() {
        "H.264" => "h264",
        "H.265 / HEVC" => "hevc",
        "AV1" => "av1",
        "ProRes" => "prores",
        "DNxHR" => "dnxhr",
        _ => match request.profile {
            OutputProfile::UniversalMp4 => "h264",
            OutputProfile::EditingProres => "prores",
            OutputProfile::ArchiveHevc => "hevc",
            OutputProfile::WebmAv1 => "av1",
        },
    }
    .to_owned()
}

fn cpu_encoder(codec: &str) -> &'static str {
    match codec {
        "hevc" => "libx265",
        "av1" => "libsvtav1",
        "prores" => "prores_ks",
        "dnxhr" => "dnxhd",
        _ => "libx264",
    }
}

fn gpu_encoder(tools: &FfmpegTools, codec: &str) -> Option<&'static str> {
    let candidates: &[&str] = match codec {
        "hevc" => &["hevc_nvenc", "hevc_amf", "hevc_qsv"],
        "av1" => &["av1_nvenc", "av1_amf", "av1_qsv"],
        "prores" | "dnxhr" => &[],
        _ => &["h264_nvenc", "h264_amf", "h264_qsv"],
    };
    candidates
        .iter()
        .copied()
        .find(|encoder| tools.encoders.contains(*encoder))
}

fn run_conversion(
    ffmpeg: &Path,
    request: &ConversionRequest,
    output: &Path,
    encoder: &'static str,
    gpu: bool,
) -> Result<&'static str, ConversionError> {
    let mut command = Command::new(ffmpeg);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    command.arg("-i").arg(&request.input);
    command.args(["-map", "0:v?", "-map", "0:a?"]);
    command.args(["-c:v", encoder]);

    if gpu {
        if encoder.ends_with("_nvenc") {
            command.args(["-preset", "p5"]);
            if request.advanced.bitrate.trim().is_empty() {
                command.args([
                    "-rc",
                    "vbr",
                    "-cq:v",
                    &quality_value(request, 23),
                    "-b:v",
                    "0",
                ]);
            }
        } else if encoder.ends_with("_amf") {
            command.args(["-quality", "balanced"]);
            if request.advanced.bitrate.trim().is_empty() {
                command.args([
                    "-qp_i",
                    &quality_value(request, 22),
                    "-qp_p",
                    &quality_value(request, 24),
                ]);
            }
        } else if encoder.ends_with("_qsv") {
            command.args(["-preset", "medium"]);
            if request.advanced.bitrate.trim().is_empty() {
                command.args(["-global_quality", &quality_value(request, 23)]);
            }
        }
    } else {
        match encoder {
            "libsvtav1" => {
                command.args(["-preset", "6"]);
                if request.advanced.bitrate.trim().is_empty() {
                    command.args(["-crf", &quality_value(request, 30)]);
                }
            }
            "prores_ks" => {
                command.args(["-profile:v", "3"]);
            }
            "dnxhd" => {
                command.args(["-b:v", "185M"]);
            }
            _ => {
                command.args(["-preset", "medium"]);
                if request.advanced.bitrate.trim().is_empty() {
                    command.args(["-crf", &quality_value(request, 21)]);
                }
            }
        };
    }

    if !request.advanced.bitrate.trim().is_empty() {
        command.args(["-b:v", request.advanced.bitrate.trim()]);
    }
    command.args([
        "-c:a",
        audio_encoder(request.advanced.audio_codec.as_str(), request.profile),
    ]);
    if matches!(request.advanced.audio_codec.as_str(), "Automático" | "")
        && request.profile == OutputProfile::EditingProres
    {
        command.args(["-c:a", "pcm_s16le"]);
    }
    if let Some(rate) = frame_rate(&request.advanced.frame_rate) {
        command.args(["-r", rate]);
    }
    if let Some((width, height)) = resolution(&request.advanced.resolution) {
        command.args([
            "-vf",
            &format!("scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"),
        ]);
    }
    let pixel_format = match request.advanced.bit_depth.as_str() {
        "8 bits" => Some("yuv420p"),
        "10 bits" => Some("yuv420p10le"),
        "12 bits" => Some("yuv420p12le"),
        _ => None,
    };
    if let Some(pixel_format) = pixel_format {
        command.args(["-pix_fmt", pixel_format]);
    }
    if request.advanced.container == "MP4" || output.extension().is_some_and(|ext| ext == "mp4") {
        command.args(["-movflags", "+faststart"]);
    }
    command.arg(output);

    let result = command
        .output()
        .map_err(|error| ConversionError::EngineUnavailable(error.to_string()))?;
    if result.status.success() {
        Ok(encoder)
    } else {
        let message = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        Err(ConversionError::Processing(if message.is_empty() {
            format!("FFmpeg terminou com código {}.", result.status)
        } else {
            message
        }))
    }
}

fn audio_encoder(selection: &str, profile: OutputProfile) -> &'static str {
    match selection {
        "Opus" => "libopus",
        "PCM" => "pcm_s16le",
        "AAC" => "aac",
        _ if profile == OutputProfile::EditingProres => "pcm_s16le",
        _ if profile == OutputProfile::WebmAv1 => "libopus",
        _ => "aac",
    }
}

fn quality_value(request: &ConversionRequest, default: u32) -> String {
    let value = match request.advanced.quality.as_str() {
        "Alta" => 18,
        "Equilibrada" => 23,
        "Compacta" => 28,
        _ => default,
    };
    value.to_string()
}

fn frame_rate(value: &str) -> Option<&'static str> {
    match value {
        "24 FPS" => Some("24"),
        "25 FPS" => Some("25"),
        "30 FPS" => Some("30"),
        "50 FPS" => Some("50"),
        "60 FPS" => Some("60"),
        _ => None,
    }
}

fn resolution(value: &str) -> Option<(u32, u32)> {
    match value {
        "3840 × 2160" => Some((3840, 2160)),
        "2560 × 1440" => Some((2560, 1440)),
        "1920 × 1080" => Some((1920, 1080)),
        "1280 × 720" => Some((1280, 720)),
        _ => None,
    }
}

fn temporary_output_path(output: &Path) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    let extension = output.extension().map(|ext| ext.to_string_lossy());
    let file_name = match extension {
        Some(extension) => format!(
            "{stem}.ultraconverter-{}-{stamp}.{extension}",
            std::process::id()
        ),
        None => format!("{stem}.ultraconverter-{}-{stamp}", std::process::id()),
    };
    output.with_file_name(file_name)
}

fn publish_output(temp: &Path, output: &Path, overwrite: bool) -> Result<(), String> {
    if output.exists() {
        if !overwrite {
            return Err(format!("O destino {} já existe.", output.display()));
        }
        std::fs::remove_file(output).map_err(|error| {
            format!("Não foi possível substituir o arquivo de destino: {error}")
        })?;
    }
    std::fs::rename(temp, output)
        .map_err(|error| format!("Não foi possível salvar o arquivo convertido: {error}"))
}

fn remove_if_exists(path: &Path) {
    let _ = std::fs::remove_file(path);
}
