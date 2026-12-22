//! Keeps provider requests away from loopback, private and link-local addresses.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::ClientBuilder;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

use crate::LlmError;

/// Checks a provider base URL. With `allow_private` false it must be https and must not name a
/// local host or a non-public IP address.
pub(crate) fn check_url(url: &str, allow_private: bool) -> Result<(), LlmError> {
    let url = Url::parse(url).map_err(|_| blocked("not a valid URL"))?;
    let https = match url.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err(blocked("the URL must start with http:// or https://")),
    };
    let host = url.host().ok_or_else(|| blocked("the URL has no host"))?;
    if allow_private {
        return Ok(());
    }
    if !https {
        return Err(blocked("https is required"));
    }
    let public = match host {
        Host::Domain(name) => !is_local_name(name),
        Host::Ipv4(ip) => is_public(ip.into()),
        Host::Ipv6(ip) => is_public(ip.into()),
    };
    if public { Ok(()) } else { Err(blocked("loopback, private and link-local hosts are not allowed")) }
}

/// Makes a client refuse non-public addresses when it connects, unless private hosts are allowed.
/// `check_url` only sees IP literals; this also covers a public name that resolves to one.
pub(crate) fn harden(builder: ClientBuilder, allow_private: bool) -> ClientBuilder {
    if allow_private {
        return builder;
    }
    // A proxy would resolve the host itself, out of this resolver's sight.
    builder.no_proxy().dns_resolver(PublicOnly)
}

/// The system resolver, minus every address that is not public.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = found.filter(|addr| is_public(addr.ip())).collect();
            if public.is_empty() {
                return Err(blocked("the host does not resolve to a public address").into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

fn blocked(reason: &str) -> LlmError {
    LlmError::Blocked(reason.to_owned())
}

fn is_local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    name == "localhost" || [".localhost", ".local", ".internal"].iter().any(|suffix| name.ends_with(suffix))
}

/// Whether `ip` is globally routable.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => match embedded_v4(ip) {
            Some(inner) => is_public_v4(inner),
            None => is_public_v6(ip),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let special = a == 0 // "this network", including the unspecified address
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local() // includes the 169.254.169.254 metadata address
        || ip.is_multicast()
        || ip.is_documentation()
        || (a == 100 && b & 0xc0 == 64) // carrier-grade NAT, 100.64.0.0/10
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments, 192.0.0.0/24
        || (a == 198 && b & 0xfe == 18) // benchmarking, 198.18.0.0/15
        || a >= 240; // reserved, including broadcast
    !special
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    let special = ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || (segments[0] == 0x2001 && segments[1] == 0x0db8); // documentation
    !special
}

/// The IPv4 address that an IPv6 address stands for: IPv4-mapped, IPv4-compatible (which is
/// where `::` and `::1` are caught), NAT64 and 6to4.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let join = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match ip.segments() {
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => Some(join(high, low)),
        [0x2002, high, low, ..] => Some(join(high, low)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Kind, ProviderConfig, build};

    #[test]
    fn address_predicate() {
        let private = [
            "0.0.0.0",
            "0.1.2.3",
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.10",
            "169.254.169.254",
            "169.254.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "198.51.100.7",
            "203.0.113.9",
            "198.18.0.1",
            "224.0.0.1",
            "239.255.255.250",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.1.2.3",
            "::ffff:169.254.169.254",
            "::ffff:192.168.0.1",
            "::127.0.0.1",
            "::10.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "2002:7f00:1::",
            "2002:c0a8:101::1",
        ];
        for ip in private {
            assert!(!is_public(ip.parse().unwrap()), "{ip} must be refused");
        }
        let public = [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "192.0.1.1",
            "198.17.255.255",
            "198.20.0.1",
            "223.255.255.254",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::1",
        ];
        for ip in public {
            assert!(is_public(ip.parse().unwrap()), "{ip} must be allowed");
        }
    }

    #[test]
    fn url_policy() {
        let always_refused = ["", "api.openai.com/v1", "ftp://example.com", "file:///etc/passwd", "https://"];
        for url in always_refused {
            for allow_private in [false, true] {
                let result = check_url(url, allow_private);
                assert!(
                    matches!(result, Err(LlmError::Blocked(_))),
                    "{url:?} with allow_private={allow_private}: {result:?}"
                );
            }
        }

        let public = [
            "https://api.openai.com/v1",
            "https://api.anthropic.com",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "https://8.8.8.8/v1",
            "https://[2606:4700:4700::1111]/v1",
            "https://localhost.example.com/v1",
        ];
        for url in public {
            for allow_private in [false, true] {
                assert_eq!(check_url(url, allow_private), Ok(()), "{url}");
            }
        }

        let private_only = [
            "http://api.openai.com/v1",
            "http://localhost:11434/v1",
            "https://localhost/v1",
            "https://LOCALHOST./v1",
            "https://api.localhost/v1",
            "https://printer.local/v1",
            "https://metadata.google.internal/",
            "https://127.0.0.1:8080/v1",
            "https://2130706433/v1",
            "https://0x7f.1/v1",
            "https://10.0.0.5/v1",
            "https://192.168.1.20:1234/v1",
            "https://169.254.169.254/latest/meta-data",
            "https://100.64.0.1/v1",
            "https://0.0.0.0/v1",
            "https://[::1]:8000/v1",
            "https://[::ffff:127.0.0.1]/v1",
            "https://[fd00::1]/v1",
            "https://[fe80::1]/v1",
        ];
        for url in private_only {
            assert!(matches!(check_url(url, false), Err(LlmError::Blocked(_))), "{url} must be refused");
            assert_eq!(check_url(url, true), Ok(()), "{url}");
        }
    }

    #[tokio::test]
    async fn resolver_drops_private_addresses() {
        let error = PublicOnly
            .resolve("localhost".parse().unwrap())
            .await
            .err()
            .expect("localhost resolves only to loopback addresses");
        assert!(matches!(error.downcast_ref::<LlmError>(), Some(LlmError::Blocked(_))));
    }

    #[test]
    fn build_applies_the_url_policy() {
        let cfg = |kind, base_url: &str, allow_private_hosts| ProviderConfig {
            kind,
            base_url: base_url.to_owned(),
            api_key: Some("test-key".to_owned()),
            allow_private_hosts,
            timeout: Duration::from_secs(5),
        };
        for kind in [Kind::Anthropic, Kind::OpenAi] {
            let refused = build(&cfg(kind, "http://localhost:11434/v1", false));
            assert!(matches!(refused, Err(LlmError::Blocked(_))));
            assert!(build(&cfg(kind, "http://localhost:11434/v1", true)).is_ok());
            assert!(build(&cfg(kind, "https://api.example.com/v1", false)).is_ok());
        }
    }
}
