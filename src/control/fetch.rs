//! A lesson set from a link (#624): `snowlearner pack add https://…`. The text
//! it brings is data only: it goes through `pack check` like a file.
//!
//! What a link may make the app do is kept small: https only, every hop
//! checked (redirects are followed here, never by the HTTP client, so each
//! new address is checked again), at most [`MAX_REDIRECTS`] of them, never a
//! host on the learner's own machine or network, and never more than
//! [`MAX_BYTES`] read. The host is checked on the addresses it resolves to;
//! the client resolves it again to connect, so a name that changes its answer
//! in between is not caught (no pinning yet).

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::time::Duration;
use ureq::http::Uri;

/// Most bytes a set may take: 120 lessons fit in far less.
pub const MAX_BYTES: u64 = 512 * 1024;
/// Most redirects followed before giving up.
pub const MAX_REDIRECTS: usize = 3;
/// Tests only: with `1` here, a debug build accepts plain http and hosts on
/// this machine, so tests can serve a set from a local server. A release build
/// never reads it (`cfg!(debug_assertions)`), so a learner cannot turn it on.
pub const TEST_LOCAL_ENV: &str = "SNOWLEARNER_TEST_LOCAL_LINKS";

/// Why a link was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not an https address (or a redirect to one that is not).
    NotHttps(String),
    /// A host on this machine or its network.
    PrivateHost(String),
    /// More than [`MAX_REDIRECTS`] redirects.
    TooManyRedirects,
    /// More than [`MAX_BYTES`].
    TooBig,
    /// Not text.
    NotText,
    /// The address is malformed, the host is unknown, or the server failed.
    Failed(String),
}

/// Whether this looks like a link rather than a file path.
pub fn is_link(source: &str) -> bool {
    let lower = source.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn allow_local() -> bool {
    cfg!(debug_assertions) && std::env::var(TEST_LOCAL_ENV).is_ok_and(|v| v == "1")
}

/// The text of the set at `url`, following at most [`MAX_REDIRECTS`]
/// redirects, each one checked like the first address.
pub fn fetch(url: &str) -> Result<String, Refusal> {
    let local = allow_local();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("snowlearner")
        .build()
        .into();
    let mut current: Uri = url.trim().parse().map_err(|_| Refusal::Failed(url.to_string()))?;
    for hop in 0..=MAX_REDIRECTS {
        check_target(&current, local, resolve)?;
        let reply = agent.get(current.to_string()).call().map_err(|e| Refusal::Failed(e.to_string()))?;
        let status = reply.status();
        if status.is_redirection() {
            if hop == MAX_REDIRECTS {
                return Err(Refusal::TooManyRedirects);
            }
            let location = reply
                .headers()
                .get("location")
                .and_then(|l| l.to_str().ok())
                .ok_or_else(|| Refusal::Failed(format!("{status} without a location")))?;
            current = join(&current, location)?;
            continue;
        }
        if !status.is_success() {
            return Err(Refusal::Failed(status.to_string()));
        }
        let mut bytes = Vec::new();
        reply
            .into_body()
            .into_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| Refusal::Failed(e.to_string()))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Refusal::TooBig);
        }
        return String::from_utf8(bytes).map_err(|_| Refusal::NotText);
    }
    Err(Refusal::TooManyRedirects)
}

/// `location` read against `base`: an absolute address, or a path on the
/// same host.
fn join(base: &Uri, location: &str) -> Result<Uri, Refusal> {
    let failed = || Refusal::Failed(location.to_string());
    if is_link(location) {
        return location.parse().map_err(|_| failed());
    }
    let (scheme, authority) = (base.scheme_str().ok_or_else(failed)?, base.authority().ok_or_else(failed)?);
    let path = if location.starts_with('/') {
        location.to_string()
    } else {
        let dir = base.path().rsplit_once('/').map_or("", |(d, _)| d);
        format!("{dir}/{location}")
    };
    format!("{scheme}://{authority}{path}").parse().map_err(|_| failed())
}

fn resolve(host: &str, port: u16) -> Result<Vec<IpAddr>, Refusal> {
    let addrs = (host, port).to_socket_addrs().map_err(|e| Refusal::Failed(format!("{host}: {e}")))?;
    Ok(addrs.map(|a| a.ip()).collect())
}

/// Whether `uri` may be asked: https, and a host that resolves only to public
/// addresses. `local` (tests) lets plain http and this machine through.
fn check_target(
    uri: &Uri,
    local: bool,
    resolve: impl Fn(&str, u16) -> Result<Vec<IpAddr>, Refusal>,
) -> Result<(), Refusal> {
    let text = uri.to_string();
    let https = uri.scheme_str() == Some("https");
    if !https && !(local && uri.scheme_str() == Some("http")) {
        return Err(Refusal::NotHttps(text));
    }
    let host = uri.host().ok_or_else(|| Refusal::Failed(text.clone()))?;
    if local {
        return Ok(());
    }
    let name = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        return Err(Refusal::PrivateHost(name));
    }
    let ips = match name.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => resolve(&name, uri.port_u16().unwrap_or(443))?,
    };
    if ips.is_empty() || ips.iter().any(|ip| !is_public(*ip)) {
        return Err(Refusal::PrivateHost(name));
    }
    Ok(())
}

/// Whether `ip` is on the open internet: not this machine, not a private,
/// shared, link-local, multicast or unspecified address.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public_v4(v4),
            None => is_public_v6(v6),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let shared = a == 100 && (64..128).contains(&b); // 100.64.0.0/10, carrier NAT
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || shared
        || a == 0)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    let unique_local = first & 0xfe00 == 0xfc00; // fc00::/7
    let link_local = first & 0xffc0 == 0xfe80; // fe80::/10
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || unique_local || link_local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(s: &str) -> Uri {
        s.parse().unwrap()
    }

    fn public(_: &str, _: u16) -> Result<Vec<IpAddr>, Refusal> {
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }

    #[test]
    fn private_and_local_addresses_are_not_public() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.10",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip} must be refused");
        }
    }

    #[test]
    fn internet_addresses_are_public() {
        for ip in ["93.184.216.34", "1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(is_public(ip.parse().unwrap()), "{ip} is on the internet");
        }
    }

    #[test]
    fn only_https_to_a_public_host_may_be_asked() {
        assert_eq!(check_target(&uri("https://example.com/set.toml"), false, public), Ok(()));
        assert!(matches!(check_target(&uri("http://example.com/set.toml"), false, public), Err(Refusal::NotHttps(_))));
        assert!(matches!(check_target(&uri("ftp://example.com/x"), false, public), Err(Refusal::NotHttps(_))));
        for host in ["https://localhost/x", "https://app.localhost/x", "https://127.0.0.1/x", "https://[::1]/x"] {
            assert!(matches!(check_target(&uri(host), false, public), Err(Refusal::PrivateHost(_))), "{host}");
        }
    }

    #[test]
    fn a_name_that_resolves_to_this_network_is_refused() {
        let inside = |_: &str, _: u16| Ok(vec!["8.8.8.8".parse().unwrap(), "192.168.0.2".parse().unwrap()]);
        let err = check_target(&uri("https://sets.example.com/a.toml"), false, inside);
        assert_eq!(err, Err(Refusal::PrivateHost("sets.example.com".into())), "one private answer is enough");
    }

    #[test]
    fn the_test_switch_lets_a_local_server_through_but_never_another_scheme() {
        assert_eq!(check_target(&uri("http://127.0.0.1:8080/x"), true, public), Ok(()));
        assert!(matches!(check_target(&uri("ftp://127.0.0.1/x"), true, public), Err(Refusal::NotHttps(_))));
    }

    #[test]
    fn a_redirect_is_read_against_the_address_it_came_from() {
        let base = uri("https://a.example.com/sets/one.toml");
        assert_eq!(join(&base, "/other.toml").unwrap(), uri("https://a.example.com/other.toml"));
        assert_eq!(join(&base, "two.toml").unwrap(), uri("https://a.example.com/sets/two.toml"));
        assert_eq!(join(&base, "http://evil.example/x").unwrap(), uri("http://evil.example/x"));
        assert!(matches!(
            check_target(&join(&base, "http://evil.example/x").unwrap(), false, public),
            Err(Refusal::NotHttps(_))
        ));
    }

    #[test]
    fn links_are_told_from_paths() {
        assert!(is_link("https://x.dev/a.toml") && is_link("HTTP://x.dev/a.toml"));
        assert!(!is_link("sets/https.toml") && !is_link("/tmp/a.toml"));
    }
}
