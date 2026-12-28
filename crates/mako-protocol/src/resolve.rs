use std::cmp::Reverse;
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::{Name, RData};

pub const DEFAULT_PORT: u16 = 25565;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

pub trait SrvLookup {
    fn lookup(&self, name: &str) -> Option<Endpoint>;
}

impl<F: Fn(&str) -> Option<Endpoint>> SrvLookup for F {
    fn lookup(&self, name: &str) -> Option<Endpoint> {
        self(name)
    }
}

pub struct SystemDns;

impl SrvLookup for SystemDns {
    fn lookup(&self, name: &str) -> Option<Endpoint> {
        srv_records(name)
            .into_iter()
            .min_by_key(|(priority, weight, _)| (*priority, Reverse(*weight)))
            .map(|(_, _, endpoint)| endpoint)
    }
}

/// The first record of the answer, whatever its priority: the one the 1.21.11 client takes.
pub struct FirstRecord;

impl SrvLookup for FirstRecord {
    fn lookup(&self, name: &str) -> Option<Endpoint> {
        srv_records(name)
            .into_iter()
            .next()
            .map(|(_, _, endpoint)| endpoint)
    }
}

fn ask<T>(lookup: impl AsyncFnOnce(TokioResolver) -> Option<T>) -> Option<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(async {
        let mut builder = TokioResolver::builder_tokio().ok()?;
        let options = builder.options_mut();
        options.timeout = LOOKUP_TIMEOUT;
        options.attempts = 1;
        lookup(builder.build().ok()?).await
    })
}

/// Priority, weight and target of each SRV record, in the order of the answer.
fn srv_records(name: &str) -> Vec<(u16, u16, Endpoint)> {
    ask(async |resolver| {
        let answer = resolver.srv_lookup(format!("{name}.")).await.ok()?;
        let records = answer
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::SRV(srv) => Some((
                    srv.priority,
                    srv.weight,
                    Endpoint {
                        host: srv.target.to_ascii(),
                        port: srv.port,
                    },
                )),
                _ => None,
            })
            .collect();
        Some(records)
    })
    .unwrap_or_default()
}

/// The name of an address, if that name leads back to the address.
pub fn name_of(address: IpAddr) -> Option<String> {
    ask(async |resolver| {
        let answer = resolver.reverse_lookup(Name::from(address)).await.ok()?;
        let name = answer
            .answers()
            .iter()
            .find_map(|record| match &record.data {
                RData::PTR(ptr) => Some(ptr.0.to_ascii()),
                _ => None,
            })?;
        let back = resolver.lookup_ip(name.as_str()).await.ok()?;
        back.iter()
            .any(|found| found == address)
            .then(|| name.trim_end_matches('.').to_owned())
    })
}

pub fn split_address(address: &str) -> Option<(String, Option<u16>)> {
    if let Some(rest) = address.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        let port = match tail {
            "" => None,
            _ => Some(tail.strip_prefix(':')?.parse().ok()?),
        };
        return Some((host.to_owned(), port));
    }
    if address.parse::<Ipv6Addr>().is_ok() {
        return Some((address.to_owned(), None));
    }
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse().ok()?)),
        None => (address, None),
    };
    if host.is_empty() || host.contains(':') {
        return None;
    }
    Some((host.to_owned(), port))
}

pub fn resolve_with(lookup: &impl SrvLookup, host: &str, port: Option<u16>) -> Endpoint {
    let fallback = || Endpoint {
        host: host.to_owned(),
        port: port.unwrap_or(DEFAULT_PORT),
    };
    if port.is_some() || host.parse::<IpAddr>().is_ok() {
        return fallback();
    }
    match lookup.lookup(&format!("_minecraft._tcp.{host}")) {
        Some(found) => {
            let target = found.host.strip_suffix('.').unwrap_or(&found.host);
            if target.is_empty() {
                fallback()
            } else {
                Endpoint {
                    host: target.to_owned(),
                    port: found.port,
                }
            }
        }
        None => fallback(),
    }
}

pub fn resolve(host: &str, port: Option<u16>) -> Endpoint {
    resolve_with(&SystemDns, host, port)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn endpoint(host: &str, port: u16) -> Endpoint {
        Endpoint {
            host: host.to_owned(),
            port,
        }
    }

    fn answering(host: &'static str, port: u16) -> impl Fn(&str) -> Option<Endpoint> {
        move |_| Some(endpoint(host, port))
    }

    #[test]
    fn no_port_and_a_record_uses_the_target_and_its_port() {
        let asked = RefCell::new(Vec::new());
        let lookup = |name: &str| {
            asked.borrow_mut().push(name.to_owned());
            Some(endpoint("proxy.holypvp.net", 25570))
        };
        assert_eq!(
            resolve_with(&lookup, "holypvp.net", None),
            endpoint("proxy.holypvp.net", 25570)
        );
        assert_eq!(*asked.borrow(), ["_minecraft._tcp.holypvp.net"]);
    }

    #[test]
    fn no_port_and_no_record_uses_the_default_port() {
        let lookup = |_: &str| -> Option<Endpoint> { None };
        assert_eq!(
            resolve_with(&lookup, "example.org", None),
            endpoint("example.org", 25565)
        );
    }

    #[test]
    fn an_explicit_port_skips_the_lookup() {
        let lookup = |_: &str| -> Option<Endpoint> { panic!("must not look up") };
        assert_eq!(
            resolve_with(&lookup, "arcane.cc", Some(25565)),
            endpoint("arcane.cc", 25565)
        );
        assert_eq!(
            resolve_with(&lookup, "arcane.cc", Some(1234)),
            endpoint("arcane.cc", 1234)
        );
    }

    #[test]
    fn ip_literals_skip_the_lookup() {
        let lookup = |_: &str| -> Option<Endpoint> { panic!("must not look up") };
        assert_eq!(
            resolve_with(&lookup, "192.168.1.20", None),
            endpoint("192.168.1.20", 25565)
        );
        assert_eq!(resolve_with(&lookup, "::1", None), endpoint("::1", 25565));
    }

    #[test]
    fn a_trailing_dot_on_the_target_is_removed() {
        assert_eq!(
            resolve_with(&answering("mc.arcane.cc.", 25565), "arcane.cc", None),
            endpoint("mc.arcane.cc", 25565)
        );
    }

    #[test]
    fn a_root_target_means_no_service_and_falls_back() {
        assert_eq!(
            resolve_with(&answering(".", 0), "arcane.cc", None),
            endpoint("arcane.cc", 25565)
        );
    }

    #[test]
    fn split_address_reads_host_and_optional_port() {
        assert_eq!(split_address("arcane.cc"), Some(("arcane.cc".into(), None)));
        assert_eq!(
            split_address("arcane.cc:25565"),
            Some(("arcane.cc".into(), Some(25565)))
        );
        assert_eq!(
            split_address("127.0.0.1:25570"),
            Some(("127.0.0.1".into(), Some(25570)))
        );
        assert_eq!(split_address("host:notaport"), None);
        assert_eq!(split_address("host:99999"), None);
        assert_eq!(split_address(""), None);
        assert_eq!(split_address(":25565"), None);
    }

    #[test]
    fn split_address_reads_ipv6() {
        assert_eq!(
            split_address("[::1]:25565"),
            Some(("::1".into(), Some(25565)))
        );
        assert_eq!(split_address("[::1]"), Some(("::1".into(), None)));
        assert_eq!(split_address("::1"), Some(("::1".into(), None)));
        assert_eq!(split_address("[::1"), None);
        assert_eq!(split_address("[::1]x"), None);
        assert_eq!(split_address("[nothex]:25565"), None);
    }
}
