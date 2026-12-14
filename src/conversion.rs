use std::path::PathBuf;

use crate::{hardware::Acceleration, profiles::OutputProfile};

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "native-ffmpeg"), allow(dead_code))]
pub struct ConversionRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub profile: OutputProfile,
    pub acceleration: Acceleration,
    pub advanced: AdvancedOptions,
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

#[derive(Debug, thiserror::Error)]
pub enum ConversionError {
    #[error("O mecanismo FFmpeg vinculado não está disponível: {0}")]
    EngineUnavailable(String),
    #[cfg(feature = "native-ffmpeg")]
    #[error("Este perfil precisa de um codificador que não está instalado: {0}")]
    EncoderUnavailable(String),
    #[cfg(feature = "native-ffmpeg")]
    #[error("O processamento falhou: {0}")]
    Processing(String),
}

/// Conversion pipeline contract. Probe and hardware detection use linked libav*;
/// the encoder pipeline is kept behind this interface so unsupported work is never
/// presented as a successful conversion.
pub trait MediaEngine {
    fn convert(&self, request: &ConversionRequest) -> Result<(), ConversionError>;
}

pub struct FfmpegEngine;

impl MediaEngine for FfmpegEngine {
    fn convert(&self, request: &ConversionRequest) -> Result<(), ConversionError> {
        #[cfg(not(feature = "native-ffmpeg"))]
        {
            let _ = request;
            return Err(ConversionError::EngineUnavailable(
                "compile com native-ffmpeg e instale FFmpeg 7.x".into(),
            ));
        }
        #[cfg(feature = "native-ffmpeg")]
        {
            ffmpeg_next::init().map_err(|e| ConversionError::EngineUnavailable(e.to_string()))?;
            let required = match request.profile {
                OutputProfile::UniversalMp4 => "libx264",
                OutputProfile::EditingProres => "prores_ks",
                OutputProfile::ArchiveHevc => "libx265",
                OutputProfile::WebmAv1 => "libsvtav1",
            };
            if ffmpeg_next::encoder::find_by_name(required).is_none() {
                return Err(ConversionError::EncoderUnavailable(required.to_owned()));
            }
            Err(ConversionError::Processing(
                "O pipeline de transcodificação ainda não está implementado nesta versão.".into(),
            ))
        }
    }
}
