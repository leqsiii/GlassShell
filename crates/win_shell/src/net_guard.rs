//! Shared outbound HTTPS host and IP egress validation (SSRF guard) for WinHTTP clients.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

/// Returns `true` for any IP address that must never be contacted by GlassShell's HTTPS clients:
/// loopback, unspecified, RFC 1918 private, CGNAT (`100.64.0.0/10`), link-local (`169.254.0.0/16`,
/// `fe80::/10`), ULA (`fc00::/7`), documentation/benchmark/reserved, multicast, or IPv4-mapped/
/// compatible wrappers around those ranges.
pub(crate) fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_disallowed_ipv4(v4),
        IpAddr::V6(v6) => is_disallowed_ipv6(v6),
    }
}

fn is_disallowed_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    // 0.0.0.0/8 ("this network" / unspecified)
    o[0] == 0
        // 10.0.0.0/8 (RFC 1918 private)
        || o[0] == 10
        // 100.64.0.0/10 (RFC 6598 CGNAT)
        || (o[0] == 100 && (o[1] & 0xC0) == 64)
        // 127.0.0.0/8 (loopback)
        || o[0] == 127
        // 169.254.0.0/16 (link-local & cloud metadata)
        || (o[0] == 169 && o[1] == 254)
        // 172.16.0.0/12 (RFC 1918 private)
        || (o[0] == 172 && (o[1] & 0xF0) == 16)
        // 192.0.0.0/24 (IETF protocol assignments) & 192.0.2.0/24 (TEST-NET-1)
        || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
        // 192.168.0.0/16 (RFC 1918 private)
        || (o[0] == 192 && o[1] == 168)
        // 198.18.0.0/15 (benchmarking)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // 198.51.100.0/24 (TEST-NET-2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        // 203.0.113.0/24 (TEST-NET-3)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
        // 224.0.0.0/4 (multicast) & 240.0.0.0/4 (reserved/broadcast)
        || o[0] >= 224
}

fn is_disallowed_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_disallowed_ipv4(mapped);
    }
    let seg = v6.segments();
    // IPv4-compatible IPv6 (::a.b.c.d), excluding :: and ::1 handled below.
    if seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0 {
        if seg[6] == 0 && seg[7] <= 1 {
            return true;
        }
        let compat = Ipv4Addr::from([
            (seg[6] >> 8) as u8,
            (seg[6] & 0xFF) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xFF) as u8,
        ]);
        return is_disallowed_ipv4(compat);
    }
    // fc00::/7 (unique local address)
    (seg[0] & 0xFE00) == 0xFC00
        // fe80::/10 (link-local) & fec0::/10 (deprecated site-local)
        || (seg[0] & 0xFFC0) == 0xFE80
        || (seg[0] & 0xFFC0) == 0xFEC0
        // ff00::/8 (multicast)
        || (seg[0] & 0xFF00) == 0xFF00
        // 2001:db8::/32 (documentation)
        || (seg[0] == 0x2001 && seg[1] == 0x0DB8)
}

/// Parses an HTTPS URL authority into `(bare_host, optional_port)`, supporting bracketed IPv6 literals.
pub(crate) fn parse_authority_host_port(authority: &str) -> Option<(&str, Option<u16>)> {
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let (addr_str, after) = rest.split_once(']')?;
        addr_str.parse::<Ipv6Addr>().ok()?;
        if after.is_empty() {
            return Some((addr_str, None));
        }
        let port_str = after.strip_prefix(':')?;
        let port = port_str.parse::<u16>().ok()?;
        if port == 0 {
            return None;
        }
        return Some((addr_str, Some(port)));
    }
    match authority.split_once(':') {
        Some((host, port_str)) => {
            if host.is_empty() || port_str.contains(':') {
                return None;
            }
            let port = port_str.parse::<u16>().ok()?;
            if port == 0 {
                return None;
            }
            Some((host, Some(port)))
        }
        None => Some((authority, None)),
    }
}

fn is_obfuscated_numeric_host(host: &str) -> bool {
    let mut saw_label = false;
    for label in host.split('.') {
        if label.is_empty() {
            continue;
        }
        saw_label = true;
        let all_dec = label.bytes().all(|b| b.is_ascii_digit());
        let is_hex = label
            .strip_prefix("0x")
            .or_else(|| label.strip_prefix("0X"))
            .map(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap_or(false);
        if !all_dec && !is_hex {
            return false;
        }
    }
    saw_label
}

/// Returns `true` if `host` (with or without IPv6 brackets / trailing dot) is local, internal,
/// obfuscated numeric IPv4, or a disallowed IP literal.
pub(crate) fn is_blocked_hostname(host: &str) -> bool {
    let trimmed = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".home.arpa")
        || lower == "ip6-localhost"
        || lower == "ip6-loopback"
    {
        return true;
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        return is_disallowed_ip(ip);
    }
    // Reject non-canonical numeric host forms such as `2130706433`, `0x7f000001`, `0177.0.0.1`, `127.1`.
    is_obfuscated_numeric_host(&lower)
}

/// Validates `host` lexically AND resolves its DNS records, rejecting any address in a private,
/// loopback, link-local, CGNAT, multicast, reserved, or documentation range.
pub(crate) fn validate_host_public_dns(host: &str, port: u16) -> Result<(), String> {
    let bare = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if is_blocked_hostname(bare) {
        return Err(format!("Blocked disallowed destination host: {host}"));
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return if is_disallowed_ip(ip) {
            Err(format!("Blocked disallowed destination IP: {ip}"))
        } else {
            Ok(())
        };
    }
    let addrs = (bare, port)
        .to_socket_addrs()
        .map_err(|_| format!("DNS resolution failed for {bare}"))?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if is_disallowed_ip(addr.ip()) {
            return Err(format!(
                "Blocked destination {bare} resolving to disallowed IP {}",
                addr.ip()
            ));
        }
    }
    if !saw_any {
        return Err(format!("DNS returned no addresses for {bare}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_loopback_link_local_cgnat_and_ipv6_mapped_ips() {
        for blocked in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.254",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "127.1.2.3",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.254",
            "192.0.2.1",
            "192.168.0.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:100.64.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
        ] {
            let ip: IpAddr = blocked.parse().expect("valid IP literal");
            assert!(is_disallowed_ip(ip), "expected blocked IP: {blocked}");
        }

        for allowed in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.254",
            "100.128.0.1",
            "172.15.255.254",
            "172.32.0.1",
            "192.167.255.254",
            "2606:4700:4700::1111",
            "::ffff:1.1.1.1",
        ] {
            let ip: IpAddr = allowed.parse().expect("valid IP literal");
            assert!(!is_disallowed_ip(ip), "expected allowed IP: {allowed}");
        }
    }

    #[test]
    fn blocks_local_and_obfuscated_hostnames() {
        for bad in [
            "",
            "localhost",
            "LOCALHOST.",
            "api.localhost",
            "printer.local",
            "meta.internal",
            "router.home.arpa",
            "127.0.0.1",
            "[::1]",
            "2130706433",
            "0x7f000001",
            "0177.0.0.1",
            "127.1",
        ] {
            assert!(is_blocked_hostname(bad), "expected blocked host: {bad}");
        }
        assert!(!is_blocked_hostname("api.github.com"));
        assert!(!is_blocked_hostname("api.open-meteo.com"));
        assert!(!is_blocked_hostname("1.1.1.1"));
    }

    #[test]
    fn authority_parser_handles_ipv6_and_ports() {
        assert_eq!(
            parse_authority_host_port("api.github.com"),
            Some(("api.github.com", None))
        );
        assert_eq!(
            parse_authority_host_port("api.github.com:443"),
            Some(("api.github.com", Some(443)))
        );
        assert_eq!(
            parse_authority_host_port("[::1]:443"),
            Some(("::1", Some(443)))
        );
        assert_eq!(
            parse_authority_host_port("[fc00::1]"),
            Some(("fc00::1", None))
        );
        assert_eq!(parse_authority_host_port("evil@github.com"), None);
        assert_eq!(parse_authority_host_port("github.com:0"), None);
        assert_eq!(parse_authority_host_port("github.com:bad"), None);
    }
}
