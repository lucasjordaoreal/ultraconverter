#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceleration {
    Automatic,
    Gpu,
    Cpu,
}

#[derive(Clone, Debug)]
pub struct HardwareInfo {
    pub cpu: bool,
    pub gpu_encoders: Vec<String>,
}

pub fn detect() -> HardwareInfo {
    // Encoder availability is queried from the linked FFmpeg libraries at runtime.
    #[cfg(feature = "native-ffmpeg")]
    let gpu_encoders = [
        "h264_nvenc",
        "hevc_nvenc",
        "h264_amf",
        "hevc_amf",
        "h264_qsv",
        "hevc_qsv",
    ]
    .iter()
    .filter(|name| ffmpeg_next::encoder::find_by_name(name).is_some())
    .map(|s| (*s).to_owned())
    .collect();
    #[cfg(not(feature = "native-ffmpeg"))]
    let gpu_encoders = Vec::new();
    HardwareInfo {
        cpu: true,
        gpu_encoders,
    }
}
