use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hop {
    Vpn,
    Rented,
    Tor,
}

pub fn network(number: u32) -> Option<(Hop, &'static str)> {
    static LISTS: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
    let lists = LISTS.get_or_init(|| serde_json::from_str(include_str!("../data/vpn.json")).expect("vpn.json"));
    let key = number.to_string();
    [("vpn", Hop::Vpn), ("tor", Hop::Tor), ("rented", Hop::Rented)]
        .into_iter()
        .find_map(|(list, hop)| lists[list].get(&key).map(|name| (hop, name.as_str())))
}

pub fn port(port: u16) -> Option<&'static str> {
    Some(match port {
        51820 => "WireGuard",
        1194 => "OpenVPN",
        500 | 4500 => "IPsec",
        1701 => "L2TP",
        1723 => "PPTP",
        9001 | 9030 => "Tor",
        1080 => "a SOCKS proxy",
        3128 => "a web proxy",
        _ => return None,
    })
}

pub fn tunnel() -> Option<String> {
    ["1.1.1.1", "8.8.8.8"].iter().find_map(|to| {
        let out = Command::new("/sbin/route").args(["-n", "get", to]).stdin(Stdio::null()).output().ok()?;
        tunnel_in(&String::from_utf8_lossy(&out.stdout))
    })
}

fn tunnel_in(text: &str) -> Option<String> {
    let name = text.lines().find_map(|l| l.trim().strip_prefix("interface:"))?.trim();
    ["utun", "ppp", "ipsec", "tun", "tap", "wg"].iter().any(|p| name.starts_with(p)).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunnel_is_known_by_the_route_to_the_internet() {
        assert_eq!(tunnel_in("   route to: 1.1.1.1\n  interface: utun4\n"), Some("utun4".into()));
        assert_eq!(tunnel_in("   route to: 1.1.1.1\n  interface: en0\n"), None);
        assert_eq!(tunnel_in(""), None);
    }

    #[test]
    fn vpn_and_tor_networks_are_listed_by_number() {
        assert_eq!(network(209103), Some((Hop::Vpn, "Proton VPN")));
        assert_eq!(network(60729).map(|n| n.0), Some(Hop::Tor));
        assert_eq!(network(9009).map(|n| n.0), Some(Hop::Rented));
        assert_eq!(network(714), None);
        assert_eq!(port(51820), Some("WireGuard"));
        assert_eq!(port(443), None);
    }
}
