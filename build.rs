fn main() {
    println!("cargo:rerun-if-changed=icon.ico");

    #[cfg(target_os = "windows")]
    {
        embed_windows_icon();
    }
}

#[cfg(target_os = "windows")]
fn embed_windows_icon() {
    use std::{env, fs, path::PathBuf, process::Command};

    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("target architecture is set");
    let sdk_arch = match arch.as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        other => panic!("unsupported Windows icon target architecture: {other}"),
    };

    let sdk_root = env::var_os("ProgramFiles(x86)")
        .or_else(|| env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .expect("Program Files directory is available")
        .join("Windows Kits/10/bin");
    let mut versions: Vec<_> = fs::read_dir(&sdk_root)
        .unwrap_or_else(|_| panic!("Windows SDK not found at {}", sdk_root.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.reverse();

    let resource_compiler = versions
        .into_iter()
        .map(|version| version.join(sdk_arch))
        .map(|dir| dir.join("rc.exe"))
        .find(|path| path.is_file())
        .expect("Windows SDK resource compiler (rc.exe) was not found");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let rc_file = out_dir.join("ultraconverter.rc");
    let res_file = out_dir.join("ultraconverter.res");
    let icon_path =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory is set"))
            .join("icon.ico");
    let rc_contents = format!(
        "1 ICON \"{}\"\n",
        icon_path.display().to_string().replace('\\', "/")
    );
    fs::write(&rc_file, rc_contents).expect("failed to write Windows resource script");

    let status = Command::new(resource_compiler)
        .arg("/nologo")
        .arg(format!("/fo{}", res_file.display()))
        .arg(&rc_file)
        .status()
        .expect("failed to run Windows resource compiler");
    assert!(status.success(), "Windows resource compiler failed");

    println!("cargo:rustc-link-arg={}", res_file.display());
}
