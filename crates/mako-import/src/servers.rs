use std::path::Path;

use mako_mods::{MAX_SERVERS, MAX_SERVERS_FILE_BYTES};

use crate::nbt::{self, NbtError, Tag};
use crate::reader::Scan;
use crate::report::{Reason, ServerImport, note};

pub(crate) const MAX_NAME_CHARS: usize = 32;
pub(crate) const MAX_ADDRESS_CHARS: usize = 128;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

fn clean(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}

fn valid_address(address: &str) -> bool {
    !address.is_empty()
        && address.chars().count() <= MAX_ADDRESS_CHARS
        && !address.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<ServerImport>, NbtError> {
    if bytes.starts_with(&GZIP_MAGIC) {
        return Err(NbtError::Invalid);
    }
    let root = nbt::read_root(bytes)?;
    let Some(Tag::List(entries)) = root.get("servers") else {
        return Ok(Vec::new());
    };
    let mut servers: Vec<ServerImport> = Vec::new();
    for entry in entries {
        if entry.get("hidden").and_then(Tag::as_byte).unwrap_or(0) != 0 {
            continue;
        }
        let Some(address) = entry.get("ip").and_then(Tag::as_str).map(str::trim) else {
            continue;
        };
        if !valid_address(address)
            || servers
                .iter()
                .any(|known| known.address.eq_ignore_ascii_case(address))
        {
            continue;
        }
        let mut name = clean(
            entry.get("name").and_then(Tag::as_str).unwrap_or_default(),
            MAX_NAME_CHARS,
        );
        if name.is_empty() {
            name = clean(address, MAX_NAME_CHARS);
        }
        servers.push(ServerImport {
            name,
            address: address.to_string(),
            accept_textures: entry
                .get("acceptTextures")
                .and_then(Tag::as_byte)
                .map(|value| value != 0),
        });
        if servers.len() == MAX_SERVERS {
            break;
        }
    }
    Ok(servers)
}

pub(crate) fn read(scan: &mut Scan, path: &Path, label: &str) -> Option<Vec<ServerImport>> {
    let bytes = scan.bytes(path, label, MAX_SERVERS_FILE_BYTES)?;
    match parse(&bytes) {
        Ok(servers) => Some(servers),
        Err(_) => {
            scan.unmapped.push(note(label, Reason::BadFormat));
            None
        }
    }
}

pub(crate) fn read_first(scan: &mut Scan, candidates: &[(&Path, &str)]) -> Vec<ServerImport> {
    candidates
        .iter()
        .find(|(dir, _)| dir.join("servers.dat").is_file())
        .and_then(|(dir, label)| read(scan, &dir.join("servers.dat"), label))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::write;

    #[test]
    fn servers_dat_entries_become_servers_in_order() {
        let data = write::servers(&[
            &[
                ("name", Some("Hypixel"), None),
                ("ip", Some("mc.hypixel.net"), None),
                ("icon", Some("iVBORw0KGgo="), None),
                ("acceptTextures", None, Some(1)),
            ],
            &[
                ("ip", Some("  play.example.org:25566 "), None),
                ("acceptTextures", None, Some(0)),
            ],
            &[
                ("name", Some("Hidden"), None),
                ("ip", Some("h.net"), None),
                ("hidden", None, Some(1)),
            ],
            &[("name", Some("No address"), None)],
            &[
                ("name", Some("Copy"), None),
                ("ip", Some("MC.HYPIXEL.NET"), None),
            ],
            &[("name", Some("Bad"), None), ("ip", Some("a b"), None)],
            &[
                (
                    "name",
                    Some("A very long server name that goes on and on"),
                    None,
                ),
                ("ip", Some("long.net"), None),
            ],
        ]);
        let servers = parse(&data).unwrap();
        assert_eq!(
            servers,
            [
                ServerImport {
                    name: "Hypixel".into(),
                    address: "mc.hypixel.net".into(),
                    accept_textures: Some(true),
                },
                ServerImport {
                    name: "play.example.org:25566".into(),
                    address: "play.example.org:25566".into(),
                    accept_textures: Some(false),
                },
                ServerImport {
                    name: "A very long server name that goe".into(),
                    address: "long.net".into(),
                    accept_textures: None,
                },
            ]
        );
    }

    #[test]
    fn compressed_or_broken_files_are_errors_and_a_missing_list_is_empty() {
        assert!(parse(&[0x1f, 0x8b, 8, 0]).is_err());
        assert!(parse(b"not nbt").is_err());
        let mut empty = Vec::new();
        write::name(&mut empty, 10, "");
        empty.push(0);
        assert_eq!(parse(&empty).unwrap(), []);
    }

    #[test]
    fn a_long_list_is_read_whole() {
        let addresses: Vec<String> = (0..80).map(|n| format!("s{n}.net")).collect();
        let entries: Vec<Vec<write::Field>> = addresses
            .iter()
            .map(|address| vec![("ip", Some(address.as_str()), None)])
            .collect();
        let refs: Vec<&[write::Field]> = entries.iter().map(Vec::as_slice).collect();
        let servers = parse(&write::servers(&refs)).unwrap();
        assert_eq!(servers.len(), 80);
        assert_eq!(servers[79].address, "s79.net");
    }
}
