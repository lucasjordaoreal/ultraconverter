use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    ffmpeg_cli::FfmpegTools,
    hardware::Acceleration,
    profiles::OutputProfile,
    util::{configure_hidden_console, remove_file_if_exists},
};

#[derive(Clone, Debug)]
pub struct ConversionRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub profile: OutputProfile,
    pub acceleration: Acceleration,
    pub advanced: AdvancedOptions,
    pub overwrite: bool,
    pub input_duration_seconds: Option<f64>,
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

#[derive(Clone, Debug)]
pub struct ConversionProgress {
    pub percent: Option<f32>,
    pub elapsed_seconds: f64,
    pub media_seconds: f64,
    pub total_seconds: Option<f64>,
    pub speed_factor: f64,
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConversionError {
    #[error("Não foi possível iniciar o FFmpeg: {0}")]
    EngineUnavailable(String),
    #[error("O codificador {0} não está disponível nesta instalação do FFmpeg.")]
    EncoderUnavailable(String),
    #[error("Conversão cancelada.")]
    Cancelled,
    #[error("A conversão falhou: {0}")]
    Processing(String),
}

pub struct FfmpegEngine;

impl FfmpegEngine {
    pub fn convert_with_progress(
        &self,
        request: &ConversionRequest,
        cancelled: &AtomicBool,
        mut on_progress: impl FnMut(ConversionProgress),
    ) -> Result<ConversionResult, ConversionError> {
        let tools = FfmpegTools::discover().map_err(ConversionError::EngineUnavailable)?;
        let audio_only = request.profile == OutputProfile::AudioMp3;
        let codec = if audio_only {
            "mp3".to_owned()
        } else {
            selected_video_codec(request)
        };
        let cpu_encoder = if audio_only {
            "libmp3lame"
        } else {
            cpu_encoder(&codec)
        };
        if !tools.encoders.contains(cpu_encoder) {
            return Err(ConversionError::EncoderUnavailable(cpu_encoder.to_owned()));
        }

        let gpu_encoder = gpu_encoder(&tools, &codec);
        let temp_output = temporary_output_path(&request.output);
        let mut used_cpu_fallback = false;

        let result = match (audio_only, request.acceleration) {
            (true, _) => run_conversion(
                &tools.ffmpeg,
                request,
                &temp_output,
                cpu_encoder,
                false,
                cancelled,
                &mut on_progress,
            ),
            (_, Acceleration::Cpu) => run_conversion(
                &tools.ffmpeg,
                request,
                &temp_output,
                cpu_encoder,
                false,
                cancelled,
                &mut on_progress,
            ),
            (_, Acceleration::Gpu) => {
                let encoder = gpu_encoder.ok_or_else(|| {
                    ConversionError::EncoderUnavailable(format!("um encoder GPU para {codec}"))
                })?;
                run_conversion(
                    &tools.ffmpeg,
                    request,
                    &temp_output,
                    encoder,
                    true,
                    cancelled,
                    &mut on_progress,
                )
            }
            (_, Acceleration::Automatic) => {
                if let Some(encoder) = gpu_encoder {
                    match run_conversion(
                        &tools.ffmpeg,
                        request,
                        &temp_output,
                        encoder,
                        true,
                        cancelled,
                        &mut on_progress,
                    ) {
                        Ok(_) => Ok(encoder),
                        Err(ConversionError::Cancelled) => Err(ConversionError::Cancelled),
                        Err(_) => {
                            let _ = remove_file_if_exists(&temp_output);
                            used_cpu_fallback = true;
                            on_progress(ConversionProgress {
                                percent: None,
                                elapsed_seconds: 0.0,
                                media_seconds: 0.0,
                                total_seconds: request.input_duration_seconds,
                                speed_factor: 0.0,
                                message: "A GPU não concluiu; tentando novamente pela CPU.".into(),
                            });
                            run_conversion(
                                &tools.ffmpeg,
                                request,
                                &temp_output,
                                cpu_encoder,
                                false,
                                cancelled,
                                &mut on_progress,
                            )
                        }
                    }
                } else {
                    run_conversion(
                        &tools.ffmpeg,
                        request,
                        &temp_output,
                        cpu_encoder,
                        false,
                        cancelled,
                        &mut on_progress,
                    )
                }
            }
        };

        let encoder = match result {
            Ok(encoder) => encoder,
            Err(error) => {
                let _ = remove_file_if_exists(&temp_output);
                return Err(error);
            }
        };
        if cancelled.load(Ordering::Relaxed) {
            let _ = remove_file_if_exists(&temp_output);
            return Err(ConversionError::Cancelled);
        }
        if let Err(error) = publish_output(&temp_output, &request.output, request.overwrite) {
            let _ = remove_file_if_exists(&temp_output);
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
            OutputProfile::AudioMp3 => "mp3",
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
    cancelled: &AtomicBool,
    on_progress: &mut impl FnMut(ConversionProgress),
) -> Result<&'static str, ConversionError> {
    let mut command = Command::new(ffmpeg);
    configure_hidden_console(&mut command);
    command.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    command.arg("-i").arg(&request.input);
    let audio_only = request.profile == OutputProfile::AudioMp3;
    if audio_only {
        command.args(["-map", "0:a:0", "-vn", "-c:a", "libmp3lame", "-b:a", "320k"]);
    } else {
        command.args(["-map", "0:v?", "-map", "0:a?"]);
        command.args(["-c:v", encoder]);
    }

    if !audio_only && gpu {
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
    } else if !audio_only {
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

    if !audio_only && !request.advanced.bitrate.trim().is_empty() {
        command.args(["-b:v", request.advanced.bitrate.trim()]);
    }
    if !audio_only {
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
    }
    if !audio_only
        && (request.advanced.container == "MP4"
            || output.extension().is_some_and(|ext| ext == "mp4"))
    {
        command.args(["-movflags", "+faststart"]);
    }
    command.arg(output);

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| ConversionError::EngineUnavailable(error.to_string()))?;
    let stdout = child.stdout.take().ok_or_else(|| {
        ConversionError::EngineUnavailable("Não foi possível ler o progresso do FFmpeg.".into())
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        ConversionError::EngineUnavailable("Não foi possível ler os erros do FFmpeg.".into())
    })?;
    let stderr_reader = thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stderr);
        let _ = reader.read_to_string(&mut text);
        text
    });
    let (progress_tx, progress_rx) = mpsc::channel();
    let progress_reader = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            let bytes = reader
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            if bytes == 0 {
                return Ok::<(), String>(());
            }
            if let Some(value) = line
                .strip_prefix("out_time_us=")
                .or_else(|| line.strip_prefix("out_time_ms="))
                .and_then(|value| value.trim().parse::<f64>().ok())
            {
                if progress_tx.send(value).is_err() {
                    return Ok(());
                }
            }
        }
    });

    let started = Instant::now();
    let status = loop {
        if cancelled.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = progress_reader.join();
            let _ = stderr_reader.join();
            return Err(ConversionError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = progress_reader.join();
                let _ = stderr_reader.join();
                return Err(ConversionError::Processing(format!(
                    "Não foi possível aguardar o FFmpeg: {error}"
                )));
            }
        }
        if let Ok(value) = progress_rx.recv_timeout(Duration::from_millis(100)) {
            let media_seconds = value / 1_000_000.0;
            let elapsed_seconds = started.elapsed().as_secs_f64();
            let percent = request
                .input_duration_seconds
                .filter(|duration| *duration > 0.0)
                .map(|duration| (media_seconds / duration).clamp(0.0, 0.999) as f32);
            on_progress(ConversionProgress {
                percent,
                elapsed_seconds,
                media_seconds,
                total_seconds: request.input_duration_seconds,
                speed_factor: if elapsed_seconds > 0.0 {
                    media_seconds / elapsed_seconds
                } else {
                    0.0
                },
                message: format!("Convertendo com {encoder}"),
            });
        }
    };
    let progress_result = progress_reader.join().map_err(|_| {
        ConversionError::Processing("A leitura do progresso do FFmpeg foi interrompida.".into())
    })?;
    let stderr = stderr_reader.join().unwrap_or_default();
    progress_result.map_err(|error| {
        ConversionError::Processing(format!("Não foi possível ler o progresso: {error}"))
    })?;
    while let Ok(value) = progress_rx.try_recv() {
        let media_seconds = value / 1_000_000.0;
        let elapsed_seconds = started.elapsed().as_secs_f64();
        let percent = request
            .input_duration_seconds
            .filter(|duration| *duration > 0.0)
            .map(|duration| (media_seconds / duration).clamp(0.0, 0.999) as f32);
        on_progress(ConversionProgress {
            percent,
            elapsed_seconds,
            media_seconds,
            total_seconds: request.input_duration_seconds,
            speed_factor: if elapsed_seconds > 0.0 {
                media_seconds / elapsed_seconds
            } else {
                0.0
            },
            message: format!("Convertendo com {encoder}"),
        });
    }
    if status.success() {
        Ok(encoder)
    } else {
        let message = stderr.trim().to_owned();
        Err(ConversionError::Processing(if message.is_empty() {
            format!("FFmpeg terminou com código {status}.")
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

// ============================================
// FIM DA IMPLEMENTAÇÃO ASSÍNCRONA - PARTE 1
// ============================================
