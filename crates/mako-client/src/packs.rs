use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use mako_assets::ResourcePack;
use mako_client_base::pack_download::{MAX_DOWNLOAD, http_url};
use reqwest::Url;

pub use mako_client_base::pack_download::{CACHE_LIMIT, cache_folder, download};

pub const MAX_PENDING: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Remote,
    Level(PathBuf),
    Invalid,
}

pub fn source(address: &str, saves: Option<&Path>) -> Source {
    const PREFIX: &str = "level://";
    if address
        .get(..PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
    {
        let (Some(saves), true) = (saves, !address.contains("..")) else {
            return Source::Invalid;
        };
        if !address.ends_with("/resources.zip") {
            return Source::Invalid;
        }
        let Some(relative) = percent_decode(&address[PREFIX.len()..]) else {
            return Source::Invalid;
        };
        let safe = !relative.is_empty()
            && relative.split('/').all(|part| {
                !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':', '\0'])
            });
        return if safe {
            Source::Level(saves.join(relative))
        } else {
            Source::Invalid
        };
    }
    match Url::parse(address) {
        Ok(url) if http_url(&url) => Source::Remote,
        _ => Source::Invalid,
    }
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

pub fn load_level(path: &Path) -> Result<ResourcePack> {
    let file = std::fs::File::open(path).context("cannot open the world resource pack")?;
    let mut bytes = Vec::new();
    file.take(MAX_DOWNLOAD + 1)
        .read_to_end(&mut bytes)
        .context("cannot read the world resource pack")?;
    ensure!(
        bytes.len() as u64 <= MAX_DOWNLOAD,
        "world resource pack exceeds the 50 MiB limit"
    );
    ResourcePack::from_zip("Server Resource Pack".into(), bytes)
        .context("cannot open the world resource pack")
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let executable = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(executable)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    
    
    
    #[test]
    fn level_urls_stay_inside_the_saves_folder() {
        let saves = Path::new("saves");
        assert_eq!(
            source("level://My%20World/resources.zip", Some(saves)),
            Source::Level(saves.join("My World/resources.zip"))
        );
        for bad in [
            "level://../x/resources.zip",
            "level://%2e%2e/resources.zip",
            "level://world/other.zip",
            "level:///resources.zip",
            "level://a%5Cb/resources.zip",
            "level://c%3A/resources.zip",
            "level://bad%zz/resources.zip",
        ] {
            assert_eq!(source(bad, Some(saves)), Source::Invalid, "{bad}");
        }
        assert_eq!(source("level://world/resources.zip", None), Source::Invalid);
        assert_eq!(source("https://example.com/r.zip", None), Source::Remote);
        assert_eq!(source("ftp://example.com/r.zip", None), Source::Invalid);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn level_pack_loads_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("resources.zip");
        std::fs::write(&path, include_bytes!("../tests/fixtures/resource-pack.zip")).unwrap();
        assert_eq!(
            load_level(&path).unwrap().description,
            "Resource pack download test"
        );
        assert!(load_level(&dir.path().join("missing.zip")).is_err());
    }

    
    }
