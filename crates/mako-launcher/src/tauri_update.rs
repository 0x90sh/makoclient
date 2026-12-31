use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mako_launcher_core::delta::{self, DeltaError, Prepared};
use mako_launcher_core::update::{
    self, Channel, FullInstall, InstallKind, Phase, Retry, Settings, Staged, Updates,
};
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub fn install_kind(bundle: Option<BundleType>) -> InstallKind {
    match bundle {
        Some(BundleType::Nsis) => InstallKind::Nsis,
        Some(BundleType::AppImage) => InstallKind::AppImage,
        _ => InstallKind::Other,
    }
}

pub fn is_offline(error: &UpdaterError) -> bool {
    matches!(error, UpdaterError::Reqwest(_) | UpdaterError::Network(_))
}

pub fn delta_lookup() -> Option<(Vec<String>, String)> {
    let target = tauri_plugin_updater::target()?;
    Some((update::delta_platform_keys(&target), target))
}

fn friendly(error: &UpdaterError) -> String {
    match error {
        UpdaterError::Minisign(_)
        | UpdaterError::Base64(_)
        | UpdaterError::SignatureUtf8(_)
        | UpdaterError::SignedVersionMismatch { .. } => {
            "The update did not pass the signature check and was discarded."
        }
        UpdaterError::Reqwest(_) | UpdaterError::Network(_) | UpdaterError::ReleaseNotFound => {
            "Could not reach the update server."
        }
        UpdaterError::TargetNotFound(_) | UpdaterError::TargetsNotFound(_) => {
            "No update is published for this system."
        }
        UpdaterError::Io(_)
        | UpdaterError::TempDirNotFound
        | UpdaterError::TempDirNotOnSameMountPoint => "The update could not be written to disk.",
        _ => "The update could not be installed.",
    }
    .to_string()
}

struct FullUpdate {
    update: Box<Update>,
    bytes: Vec<u8>,
}

impl FullInstall for FullUpdate {
    fn install(self: Box<Self>) -> Result<(), String> {
        self.update
            .install(&self.bytes)
            .map_err(|error| friendly(&error))
    }
}

pub async fn run_check<R: Runtime>(
    app: &AppHandle<R>,
    updates: &Arc<Updates>,
    channel: Channel,
    auto_update: bool,
    manual: bool,
) {
    if let Err(message) = check_and_download(app, updates, channel, auto_update, manual).await {
        updates.fail(message);
    }
}

async fn check_and_download<R: Runtime>(
    app: &AppHandle<R>,
    updates: &Arc<Updates>,
    channel: Channel,
    auto_update: bool,
    manual: bool,
) -> Result<(), String> {
    let settings = updates
        .settings()
        .ok_or_else(|| "Updates are not available in this build.".to_string())?;
    let endpoints = settings
        .endpoints_for(channel)
        .map_err(|error| error.to_string())?;
    let updater = app
        .updater_builder()
        .pubkey(settings.pubkey.clone())
        .endpoints(endpoints)
        .and_then(|builder| builder.timeout(REQUEST_TIMEOUT).build())
        .map_err(|error| friendly(&error))?;
    let checked = match updater.check().await {
        Ok(checked) => checked,
        Err(error) if is_offline(&error) => {
            updates.set_phase(Phase::Offline);
            return Ok(());
        }
        Err(error) => return Err(friendly(&error)),
    };
    let Some(update) = checked else {
        updates.set_phase(Phase::UpToDate);
        return Ok(());
    };
    if updates.superseded() {
        return Ok(());
    }
    if !updates.can_install() {
        updates.set_phase(Phase::Available {
            version: update.version.clone(),
        });
        return Ok(());
    }
    let plan = update::retry_plan(updates.failed_version().as_deref(), &update.version, manual);
    if plan == Retry::Skip || !update::should_download(auto_update, manual) {
        updates.set_phase(Phase::Available {
            version: update.version.clone(),
        });
        return Ok(());
    }
    let version = update.version.clone();
    updates.progress(&version, 0, None);
    if let Some(install_dir) = updates
        .delta_dir()
        .map(ToOwned::to_owned)
        .filter(|_| plan == Retry::Normal && !updates.delta_failed(&version))
    {
        let prepared = try_delta(&update, settings, install_dir, updates.clone()).await;
        if let Some(prepared) = update::delta_fallback(prepared) {
            updates.stage(Staged::files(version, prepared));
            return Ok(());
        }
        if updates.superseded() {
            return Ok(());
        }
        updates.restart_progress(&version, None);
    }
    let bytes = update
        .download(
            |chunk, total| updates.progress(&version, chunk, total),
            || {},
        )
        .await
        .map_err(|error| friendly(&error))?;
    updates.stage(Staged::full(
        version,
        Box::new(FullUpdate {
            update: Box::new(update),
            bytes,
        }),
    ));
    Ok(())
}

async fn try_delta(
    update: &Update,
    settings: &Settings,
    install_dir: PathBuf,
    updates: Arc<Updates>,
) -> Result<Prepared, DeltaError> {
    let (keys, target) = delta_lookup().ok_or(DeltaError::NotPublished)?;
    let raw_json = update.raw_json.clone();
    let version = update.version.clone();
    let current_version = update.current_version.clone();
    let pubkey = settings.pubkey.clone();
    let allow_insecure = settings.allow_insecure;
    tauri::async_runtime::spawn_blocking(move || {
        let request = delta::Request {
            raw_json: &raw_json,
            platform_keys: &keys,
            target: &target,
            version: &version,
            current_version: &current_version,
            pubkey: &pubkey,
            allow_insecure,
            install_dir: &install_dir,
        };
        let fetch = delta::HttpFetch::new()?;
        delta::prepare(&request, &fetch, &mut |done, total| {
            updates.set_phase(Phase::Downloading {
                version: version.clone(),
                downloaded: done,
                total: Some(total),
            });
        })
    })
    .await
    .map_err(|_| DeltaError::Network("the update".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nsis_and_appimage_bundles_are_install_kinds() {
        assert_eq!(install_kind(None), InstallKind::Other);
        assert_eq!(install_kind(Some(BundleType::Deb)), InstallKind::Other);
        assert_eq!(install_kind(Some(BundleType::Msi)), InstallKind::Other);
        assert_eq!(install_kind(Some(BundleType::Nsis)), InstallKind::Nsis);
        assert_eq!(
            install_kind(Some(BundleType::AppImage)),
            InstallKind::AppImage
        );
    }

    #[test]
    fn only_network_errors_count_as_offline() {
        assert!(is_offline(&UpdaterError::Network("down".into())));
        assert!(!is_offline(&UpdaterError::ReleaseNotFound));
        assert!(!is_offline(&UpdaterError::TempDirNotFound));
    }

    #[test]
    fn release_manifest_offers_its_file_list_to_the_default_updater_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), serde_json::json!({ "pubkey": "key" }));
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)?;
        let platform = tauri_plugin_updater::target().ok_or("no updater target")?;
        let entry = serde_json::json!({
            "url": "https://updates.example.test/stable/9.9.9/setup.exe",
            "signature": "installer",
            "files": {
                "url": format!("https://updates.example.test/stable/9.9.9/files-{platform}.json"),
                "signature": "list",
            },
        });
        let raw_json = serde_json::json!({
            "version": "9.9.9",
            "platforms": { format!("{platform}-nsis"): entry, platform.clone(): entry },
        });
        let update = app
            .updater_builder()
            .pubkey("key")
            .endpoints(vec!["https://updates.example.test/latest.json".parse()?])?
            .build()?
            .restore_update(raw_json.clone())?
            .ok_or("9.9.9 is not offered as an update")?;
        let (keys, target) = delta_lookup().ok_or("no delta target")?;
        assert_eq!(update.version, "9.9.9");
        assert_eq!(target, platform);
        assert!(
            keys.iter()
                .any(|key| raw_json["platforms"][key]["files"].is_object()),
            "{keys:?}"
        );
        Ok(())
    }
}
