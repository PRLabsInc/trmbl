use crate::apps::{AppClass, AppInfo};
use crate::kinds::{Basis, Kind};
use crate::owners::owner_of;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::OnceLock;

pub struct Verdict {
    pub kind: Kind,
    pub basis: Basis,
    pub company: String,
    pub likely: String,
}

struct Catalog {
    services: HashMap<String, (String, Kind)>,
    apps: HashMap<String, Kind>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let services: HashMap<String, (String, Kind)> =
            serde_json::from_str(include_str!("../data/services.json")).expect("services.json");
        let apps: HashMap<String, Kind> = serde_json::from_str(include_str!("../data/apps.json")).expect("apps.json");
        Catalog { services, apps }
    })
}

pub fn service_of(host: &str) -> Option<(&'static str, Kind)> {
    #[cfg(debug_assertions)]
    if let Some(found) = crate::demo::service(host) {
        return Some(found);
    }
    let mut rest = host;
    loop {
        if let Some((company, kind)) = catalog().services.get(rest) {
            return Some((company.as_str(), *kind));
        }
        rest = rest.split_once('.')?.1;
    }
}

pub fn app_kind(app: &AppInfo) -> Option<Kind> {
    let apps = &catalog().apps;
    if let Some(kind) = app.bundle_id.as_ref().and_then(|id| apps.get(&id.to_lowercase())) {
        return Some(*kind);
    }
    let name = app.name.to_lowercase();
    match app.class {
        AppClass::Tool | AppClass::System => apps.get(&name).copied(),
        AppClass::App => None,
    }
}

pub fn site_of(host: &str) -> String {
    if host.parse::<IpAddr>().is_ok() {
        return host.to_string();
    }
    psl::domain_str(host).unwrap_or(host).to_string()
}

pub fn likely_hosts<'a>(hints: &'a [String], owner: &str) -> Vec<&'a str> {
    let owner = if owner == "Google Cloud" { "Google" } else { owner };
    let matching: Vec<&str> = hints
        .iter()
        .map(String::as_str)
        .filter(|h| service_of(h).is_some_and(|(c, _)| c.eq_ignore_ascii_case(owner)) || site_of(h).split('.').next().is_some_and(|s| s.eq_ignore_ascii_case(owner)))
        .collect();
    match (matching.is_empty(), hints) {
        (false, _) => matching,
        (true, [only]) if CARRIERS.contains(&owner) => vec![only.as_str()],
        _ => vec![],
    }
}

const CARRIERS: [&str; 7] = ["Cloudflare", "Amazon Web Services", "Akamai", "Fastly", "Google", "Microsoft", "Vercel"];

pub fn classify(app: &AppInfo, host: Option<&str>, hints: &[String], ip: IpAddr, port: u16, udp: bool) -> Verdict {
    let by_app = app_kind(app);
    let owner = owner_of(ip);
    if let Some(host) = host {
        let (company, kind) = match service_of(host) {
            Some((company, kind)) => (company.to_string(), Some(kind)),
            None => (site_of(host), None),
        };
        match (kind, by_app) {
            (Some(Kind::Web), Some(app_kind)) => {
                return Verdict { kind: app_kind, basis: Basis::App, company, likely: String::new() };
            }
            (Some(kind), _) => return Verdict { kind, basis: Basis::Name, company, likely: String::new() },
            (None, Some(app_kind)) => return Verdict { kind: app_kind, basis: Basis::App, company, likely: String::new() },
            (None, None) => {
                if let Some((kind, basis)) = by_port(port, udp) {
                    return Verdict { kind, basis, company, likely: String::new() };
                }
                return Verdict { kind: Kind::Web, basis: Basis::Name, company, likely: String::new() };
            }
        }
    }
    let company = owner.map(str::to_string).unwrap_or_else(|| ip.to_canonical().to_string());
    if let Some((kind, basis)) = by_port(port, udp) {
        return Verdict { kind, basis, company, likely: String::new() };
    }
    let likely = likely_hosts(hints, owner.unwrap_or_default());
    let text = likely.join(" or ");
    let kinds: Vec<Kind> = likely.iter().filter_map(|h| service_of(h)).map(|(_, k)| k).filter(|k| *k != Kind::Web).collect();
    if let Some(kind) = kinds.first().filter(|k| kinds.iter().all(|o| o == *k)) {
        return Verdict { kind: *kind, basis: Basis::Started, company, likely: text };
    }
    if let Some(kind) = by_app {
        return Verdict { kind, basis: Basis::App, company, likely: text };
    }
    Verdict { kind: Kind::Encrypted, basis: Basis::Address, company, likely: text }
}

fn by_port(port: u16, udp: bool) -> Option<(Kind, Basis)> {
    let kind = match (port, udp) {
        (53, _) | (853, _) => Kind::Dns,
        (123, true) => Kind::Time,
        (22, false) => Kind::Remote,
        (3389, _) | (5900, _) => Kind::Remote,
        (25, false) | (465, false) | (587, false) | (993, false) | (995, false) | (143, false) => Kind::Mail,
        (5223, false) => Kind::Push,
        (5228, false) => Kind::Push,
        (3478..=3481, true) | (19302..=19309, true) => Kind::Messages,
        (51820, true) | (1194, _) | (500, true) | (4500, true) => Kind::Vpn,
        (80, false) | (21, false) | (23, false) => Kind::Open,
        _ => return None,
    };
    Some((kind, Basis::Port))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Internet,
    LocalNetwork,
    ThisMac,
}

pub fn reach_of(ip: IpAddr) -> Reach {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            if v4.is_loopback() || v4.is_unspecified() {
                Reach::ThisMac
            } else if v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
            {
                Reach::LocalNetwork
            } else {
                Reach::Internet
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                Reach::ThisMac
            } else if v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_multicast() {
                Reach::LocalNetwork
            } else {
                Reach::Internet
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_up_names_are_matched_to_the_network_they_could_be_on() {
        let hints = vec!["daily-cloudcode-pa.googleapis.com".to_string(), "api.openai.com".to_string()];
        assert_eq!(likely_hosts(&hints, "Google"), vec!["daily-cloudcode-pa.googleapis.com"]);
        assert_eq!(likely_hosts(&hints, "OpenAI"), vec!["api.openai.com"]);
        assert!(likely_hosts(&hints, "Hetzner").is_empty());
        let one = vec!["api.sample.test".to_string()];
        assert_eq!(likely_hosts(&one, "Cloudflare"), vec!["api.sample.test"]);
        assert!(likely_hosts(&one, "Telegram").is_empty());
    }
}
