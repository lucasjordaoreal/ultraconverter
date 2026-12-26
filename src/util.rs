use std::path::Path;

pub fn configure_hidden_console(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

pub fn open_file_location(file_path: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "windows") {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(format!("/select,{}", file_path.display()));
        command
    } else if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("open");
        command.args(["-R"]).arg(file_path);
        command
    } else {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(file_path.parent().unwrap_or(file_path));
        command
    };
    configure_hidden_console(&mut command);
    command.spawn().map(|_| ())
}

/// Remove um arquivo se existir.
pub fn remove_file_if_exists(file_path: &Path) -> std::io::Result<()> {
    if file_path.exists() {
        std::fs::remove_file(file_path)?;
    }
    Ok(())
}
