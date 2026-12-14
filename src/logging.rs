pub fn initialize() {
    let _ = std::fs::create_dir_all(log_dir());
}

pub fn log_dir() -> std::path::PathBuf {
    directories::ProjectDirs::from("com", "UltraConverter", "UltraConverter")
        .map(|d| d.data_local_dir().join("logs"))
        .unwrap_or_else(|| std::env::temp_dir().join("ultraconverter-logs"))
}
