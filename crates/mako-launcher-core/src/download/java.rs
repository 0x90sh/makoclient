//! Java for players without one. Mojang offers it to every launcher, and it runs once, to build the block list.

use super::*;

/// The Java versions Mojang has for each system, the same list the Minecraft launcher reads.
pub(super) const LIST_URL: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 4096;

type List = HashMap<String, HashMap<String, Vec<Offer>>>;

#[derive(Deserialize)]
struct Offer {
    manifest: DownloadArtifact,
}

#[derive(Deserialize)]
struct Manifest {
    files: BTreeMap<String, Entry>,
}

/// Folders and links have no download. Only licence texts are links.
#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    executable: bool,
    downloads: Option<Downloads>,
}

#[derive(Deserialize)]
struct Downloads {
    raw: DownloadArtifact,
}

struct JavaFile {
    place: PathBuf,
    artifact: DownloadArtifact,
    executable: bool,
}

pub(super) struct Java {
    files: Vec<JavaFile>,
    program: PathBuf,
}

impl Java {
    pub(super) fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.artifact.size).sum()
    }
}

/// This computer in Mojang's list, or None when Mojang has no Java for it.
pub(super) fn system() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x64"),
        ("windows", "aarch64") => Some("windows-arm64"),
        ("linux", "x86_64") => Some("linux"),
        ("macos", "x86_64") => Some("mac-os"),
        ("macos", "aarch64") => Some("mac-os-arm64"),
        _ => None,
    }
}

/// Licence texts and what only a Java compiler reads are a fifth of the files' size.
fn needed(name: &str) -> bool {
    !name.split('/').any(|part| part == "legal") && !name.ends_with("/ct.sym")
}

fn place(name: &str) -> DownloadResult<PathBuf> {
    let safe = name
        .split('/')
        .all(|part| valid_id(part) && !part.contains(':'));
    safe.then(|| PathBuf::from(name))
        .ok_or_else(|| DownloadError::InvalidMetadata(format!("Java file name {name}")))
}

impl VersionDownloader {
    pub(super) fn offered_java(
        &self,
        system: &str,
        component: &str,
        cancel: &AtomicBool,
    ) -> DownloadResult<Option<Java>> {
        let list = self.fetch_bytes(
            &self.endpoints.java_url,
            MAX_LIST_BYTES,
            "Java list",
            cancel,
        )?;
        let list: List = serde_json::from_slice(&list)
            .map_err(|e| DownloadError::InvalidMetadata(format!("Java list: {e}")))?;
        let Some(offer) = list
            .get(system)
            .and_then(|java| java.get(component))
            .and_then(|offers| offers.first())
        else {
            return Ok(None);
        };
        let what = "Java file list";
        let bytes = self.fetch_bytes(&offer.manifest.url, MAX_LIST_BYTES, what, cancel)?;
        if hex_lower(&Sha1::digest(&bytes)) != normalize_sha1(&offer.manifest.sha1, what)? {
            return Err(DownloadError::ChecksumMismatch { what: what.into() });
        }
        let manifest: Manifest = serde_json::from_slice(&bytes)
            .map_err(|e| DownloadError::InvalidMetadata(format!("{what}: {e}")))?;
        let mut files = Vec::new();
        for (name, entry) in manifest.files {
            if let Some(downloads) = entry.downloads.filter(|_| needed(&name)) {
                files.push(JavaFile {
                    place: place(&name)?,
                    artifact: downloads.raw,
                    executable: entry.executable,
                });
            }
        }
        if files.len() > MAX_FILES {
            return Err(DownloadError::TooLarge {
                what: what.into(),
                max: MAX_FILES as u64,
            });
        }
        // Biggest first, as for the game's files.
        files.sort_by_key(|file| std::cmp::Reverse(file.artifact.size));
        let program = Path::new("bin").join(format!("java{}", std::env::consts::EXE_SUFFIX));
        let program = files
            .iter()
            .find(|file| file.place.ends_with(&program))
            .map(|file| file.place.clone())
            .ok_or_else(|| DownloadError::InvalidMetadata(format!("{what} without Java")))?;
        Ok(Some(Java { files, program }))
    }

    /// Puts the runtime into `dir` and returns its Java. `on_file` gets the size of every finished file.
    pub(super) fn fetch_java(
        &self,
        java: &Java,
        dir: &Path,
        cancel: &AtomicBool,
        on_file: &(dyn Fn(u64) + Sync),
    ) -> DownloadResult<PathBuf> {
        in_parallel(&java.files, cancel, |file| {
            let dest = dir.join(&file.place);
            self.ensure_file(
                &Target {
                    url: &file.artifact.url,
                    dest: &dest,
                    sha1: Some(&normalize_sha1(&file.artifact.sha1, "Java file sha1")?),
                    size: Some(file.artifact.size),
                    max_bytes: MAX_FILE_BYTES,
                    what: "Java",
                },
                cancel,
            )?;
            #[cfg(unix)]
            if file.executable {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
            }
            #[cfg(not(unix))]
            let _ = file.executable;
            on_file(file.artifact.size);
            Ok(())
        })?;
        Ok(dir.join(&java.program))
    }
}
