//! How the 1.21.11 client finds a server and what it tells it about the address, measured on the
//! real client (`dns.json` and `list.json` in `scenarios/1.21.11-network`).

use std::net::IpAddr;

use crate::resolve::{DEFAULT_PORT, Endpoint, FirstRecord, SrvLookup, name_of};

/// A server address after the lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// Where to connect.
    pub endpoint: Endpoint,
    /// The name a join puts into its handshake: the target of the SRV record as DNS has it, with
    /// the dot at its end, or the typed name; for a typed IP address the name it has.
    pub announced: String,
}

/// The SRV record counts when no port was typed, and also when the default port was.
pub fn find_with(lookup: &impl SrvLookup, host: &str, port: Option<u16>) -> Address {
    let bare = host.strip_suffix('.').unwrap_or(host);
    let asks = port.is_none_or(|port| port == DEFAULT_PORT) && bare.parse::<IpAddr>().is_err();
    let found = asks
        .then(|| lookup.lookup(&format!("_minecraft._tcp.{bare}")))
        .flatten();
    if let Some(found) = found {
        let target = found.host.strip_suffix('.').unwrap_or(&found.host);
        if !target.is_empty() {
            return Address {
                announced: format!("{target}."),
                endpoint: Endpoint {
                    host: target.to_owned(),
                    port: found.port,
                },
            };
        }
    }
    Address {
        endpoint: Endpoint {
            host: bare.to_owned(),
            port: port.unwrap_or(DEFAULT_PORT),
        },
        announced: host.to_owned(),
    }
}

/// Where a server list ping goes.
pub fn find(host: &str, port: Option<u16>) -> Address {
    find_with(&FirstRecord, host, port)
}

/// The address a join goes to and what it announces.
pub fn find_for_join(host: &str, port: Option<u16>) -> Address {
    named(find(host, port), name_of)
}

/// Puts the name of a typed IP address into the handshake, when it has one.
pub fn named(mut address: Address, name_of: impl FnOnce(IpAddr) -> Option<String>) -> Address {
    if let Ok(ip) = address.announced.parse()
        && let Some(name) = name_of(ip)
    {
        address.announced = name;
    }
    address
}

/// The id a player without an account goes by: the version 3 UUID of `OfflinePlayer:<name>`
/// (Minecraft Wiki, "Universally unique identifier"). The real client sends it with the login.
pub fn offline_uuid(name: &str) -> u128 {
    let mut digest = md5(format!("OfflinePlayer:{name}").as_bytes());
    digest[6] = digest[6] & 0x0f | 0x30;
    digest[8] = digest[8] & 0x3f | 0x80;
    u128::from_be_bytes(digest)
}

/// MD5 (RFC 1321), only for `offline_uuid`.
fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut data = input.to_vec();
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&((input.len() as u64) * 8).to_le_bytes());
    for block in data.chunks(64) {
        let m: Vec<u32> = block
            .chunks(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a
                .wrapping_add(f)
                .wrapping_add(k[i])
                .wrapping_add(m[g])
                .rotate_left(S[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str) -> Option<Endpoint> {
        (name == "_minecraft._tcp.srv.mako.test").then(|| Endpoint {
            host: "host.mako.test.".into(),
            port: 25599,
        })
    }

    #[test]
    fn a_target_of_the_root_means_no_service() {
        let root = |_: &str| {
            Some(Endpoint {
                host: ".".into(),
                port: 0,
            })
        };
        let address = find_with(&root, "a.example", None);
        assert_eq!(address.endpoint.host, "a.example");
        assert_eq!(address.endpoint.port, DEFAULT_PORT);
        assert_eq!(address.announced, "a.example");
    }

    #[test]
    fn addresses_are_not_looked_up() {
        let never = |_: &str| -> Option<Endpoint> { panic!("asked") };
        assert_eq!(find_with(&never, "192.0.2.1", None).announced, "192.0.2.1");
        assert_eq!(find_with(&never, "::1", Some(25565)).endpoint.host, "::1");
        assert_eq!(find_with(&never, "srv.mako.test", Some(1)).endpoint.port, 1);
        assert_eq!(
            find_with(&record, "srv.mako.test", None).endpoint.port,
            25599
        );
    }
}
