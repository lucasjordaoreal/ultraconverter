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

/// Remove um arquivo se existir.
pub fn remove_file_if_exists(file_path: &Path) -> std::io::Result<()> {
    if file_path.exists() {
        std::fs::remove_file(file_path)?;
    }
    Ok(())
}
