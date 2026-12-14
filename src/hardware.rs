#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceleration {
    Automatic,
    Gpu,
    Cpu,
}

#[derive(Clone, Debug)]
pub struct HardwareInfo {
    pub cpu: bool,
    pub gpu_name: Option<String>,
    pub gpu_encoders: Vec<String>,
}

pub fn detect(gpu_name: Option<String>) -> HardwareInfo {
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
    let gpu_name = gpu_name.and_then(|name| {
        let name = name.trim();
        let software_renderer = [
            "gdi generic",
            "microsoft basic render driver",
            "llvmpipe",
            "softpipe",
            "swiftshader",
        ]
        .iter()
        .any(|renderer| name.to_ascii_lowercase().contains(renderer));
        (!name.is_empty() && !software_renderer).then(|| name.to_owned())
    });
    HardwareInfo {
        cpu: true,
        gpu_name,
        gpu_encoders,
    }
}
