use std::path::Path;

/// Remove um arquivo se existir.
pub fn remove_file_if_exists(file_path: &Path) -> std::io::Result<()> {
    if file_path.exists() {
        std::fs::remove_file(file_path)?;
    }
    Ok(())
}
