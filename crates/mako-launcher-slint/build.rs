use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let conf = Path::new("../mako-launcher/tauri.conf.json");
    println!("cargo:rerun-if-changed={}", conf.display());
    // The update feed, its public key and the test switch are compiled in (`option_env!` in `src/updates.rs`).
    for name in [
        "MAKO_UPDATE_ENDPOINT",
        "MAKO_UPDATE_PUBKEY",
        "MAKO_UPDATE_ALLOW_INSECURE",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let version = std::fs::read_to_string(conf)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["version"].as_str().map(str::to_owned))
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    println!("cargo:rustc-env=MAKO_LAUNCHER_VERSION={version}");
    embed_windows_resources(&version)?;
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_edition((1, 19)),
    )?;
    Ok(())
}

// The Windows exe carries the Mako icon and the version info the Apps list and file properties show.
fn embed_windows_resources(version: &str) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let out_dir = std::env::var("OUT_DIR")?;
    if gnu && out_dir.contains(char::is_whitespace) {
        return Err(format!(
            "windres cannot build from {out_dir}; use a target folder whose path has no spaces"
        )
        .into());
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut numbers = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .chain(std::iter::repeat(0));
    let packed = (0..4).fold(0u64, |packed, _| {
        (packed << 16) | numbers.next().unwrap_or(0).min(0xffff)
    });
    let mut resource = tauri_winres::WindowsResource::new();
    resource
        .set_icon("assets/icon.ico")
        .set("FileDescription", "Mako Launcher")
        .set("ProductName", "Mako Launcher")
        .set("CompanyName", "Mako Client")
        .set("LegalCopyright", "Copyright \u{a9} 2026 Mako Client")
        .set("OriginalFilename", "mako-launcher.exe")
        .set("FileVersion", version)
        .set("ProductVersion", version)
        .set_version_info(tauri_winres::VersionInfo::FILEVERSION, packed)
        .set_version_info(tauri_winres::VersionInfo::PRODUCTVERSION, packed);
    resource.compile()?;
    Ok(())
}
