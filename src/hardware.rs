#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceleration {
    Automatic,
    Gpu,
    Cpu,
}

#[derive(Clone, Debug)]
pub struct HardwareInfo {
    pub cpu: bool,
    pub ffmpeg_available: bool,
    pub gpu_name: Option<String>,
    pub gpu_encoders: Vec<String>,
}

pub fn detect(gpu_name: Option<String>) -> HardwareInfo {
    let tools = crate::ffmpeg_cli::FfmpegTools::discover().ok();
    let gpu_encoders = tools
        .as_ref()
        .map(crate::ffmpeg_cli::FfmpegTools::gpu_encoders)
        .unwrap_or_default();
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
        ffmpeg_available: tools.is_some(),
        gpu_name,
        gpu_encoders,
    }
}
