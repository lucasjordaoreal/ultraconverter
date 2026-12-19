use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
    process::Command,
};

use crate::util::configure_hidden_console;

#[derive(Clone, Debug)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub encoders: HashSet<String>,
}

impl FfmpegTools {
    pub fn discover() -> Result<Self, String> {
        let ffmpeg = find_executable("FFMPEG_PATH", "ffmpeg.exe", "ffmpeg").ok_or_else(|| {
            "Não encontrei ffmpeg.exe. Instale o FFmpeg ou adicione-o ao PATH.".to_owned()
        })?;
        let ffprobe = find_sibling(&ffmpeg, "ffprobe.exe")
            .or_else(|| find_executable("FFPROBE_PATH", "ffprobe.exe", "ffprobe"))
            .ok_or_else(|| "Não encontrei ffprobe.exe ao lado do FFmpeg nem no PATH.".to_owned())?;

        let mut command = Command::new(&ffmpeg);
        configure_hidden_console(&mut command);
        let output = command
            .args(["-hide_banner", "-encoders"])
            .output()
            .map_err(|error| format!("Não consegui iniciar o FFmpeg: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "O FFmpeg não conseguiu listar os codificadores: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let encoders = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .map(str::to_owned)
            .collect();
        Ok(Self {
            ffmpeg,
            ffprobe,
            encoders,
        })
    }

    pub fn gpu_encoders(&self) -> Vec<String> {
        [
            "h264_nvenc",
            "hevc_nvenc",
            "av1_nvenc",
            "h264_amf",
            "hevc_amf",
            "av1_amf",
            "h264_qsv",
            "hevc_qsv",
            "av1_qsv",
        ]
        .into_iter()
        .filter(|encoder| self.encoders.contains(*encoder))
        .map(str::to_owned)
        .collect()
    }
}

fn find_executable(variable: &str, filename: &str, command: &str) -> Option<PathBuf> {
    if let Some(value) = env::var_os(variable) {
        let configured = PathBuf::from(value);
        if configured.is_file() {
            return Some(configured);
        }
        if configured.is_dir() {
            let candidate = configured.join(filename);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    env::split_paths(&env::var_os("PATH")?)
        .find_map(|directory| {
            let candidate = directory.join(filename);
            candidate.is_file().then_some(candidate)
        })
        .or_else(|| {
            // Keep Windows command lookup as a fallback for PATH entries that rely on PATHEXT.
            let candidate = PathBuf::from(command);
            let mut probe = Command::new(candidate);
            configure_hidden_console(&mut probe);
            probe
                .arg("-version")
                .output()
                .ok()
                .map(|_| PathBuf::from(command))
        })
}

fn find_sibling(executable: &Path, sibling: &str) -> Option<PathBuf> {
    let candidate = executable.parent()?.join(sibling);
    candidate.is_file().then_some(candidate)
}
