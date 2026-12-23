use crate::apps::{AppClass, AppInfo, Signer};
use crate::inspect::What;
use crate::kinds::{Kind, Wire};
use crate::owners;
use crate::store::{Amount, Bucket, Finding, Send};
use crate::vpn::{self, Hop};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    High,
    Look,
    Note,
    Clear,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::High => "High risk",
            Level::Look => "Worth a look",
            Level::Note => "Good to know",
            Level::Clear => "Nothing unusual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    pub level: Level,
    pub title: String,
    pub detail: String,
    pub todo: &'static str,
}

pub fn todo(title: &str) -> &'static str {
    match title {
        "Not encrypted" => "Avoid using the app that sent it on public or shared Wi-Fi. Check whether it has an update or a setting for secure connections.",
        "Private data sent in the open" => "Change any password that was sent, and sign out of the app that sent it. Avoid using it on shared Wi-Fi until its maker fixes it.",
        "Probably not encrypted" => "Turn on site names in Settings to know for sure. Until then, avoid using the app that sent it on shared Wi-Fi.",
        "Outdated encryption" => "Update the app that sent it. If it is already up to date, let its maker know.",
        "A drop-off site" => "If you did not just upload something yourself, look at which app sent it below. If you do not recognize that app, quit it.",
        "A tunnel to someone's own computer" => "If you are not a developer testing something, find the app below and quit it.",
        "A home or temporary server" => "Make sure you know the app that sent it, and that you expected it to reach a personal server.",
        "A name with special letters" => "Look closely at the name. If it imitates a site you use, do not sign in through the app that went there.",
        "Tor" => "If you use Tor on purpose, there is nothing to do. If not, find out why the app below uses it.",
        "VPN or proxy" => "If you use a VPN, this is expected. If not, check whether the app below set one up.",
        "Nobody is listed as the owner" => "Make sure you recognize the app that sent it. If you do not, quit it.",
        "Hides its name" => "Normal for messaging and calling apps. For any other app, make sure you recognize it.",
        "Gave no name" => "Usually harmless for a well-known app. Make sure you recognize the app below.",
        "Unusual door" => "Usually harmless for games, chat and developer tools. For anything else, check which app sent it.",
        "Sent by a program in a temporary place" => "If you did not put this program there, quit it and move it to the Bin.",
        "Sent by an unsigned program" => "Make sure you know where this program came from. If you do not, quit it.",
        "Sent by an app from no known developer" => "Nothing to do if you built it yourself or trust where it came from.",
        "Checks in on a timer" => "Usual for updates and sync. If you no longer use the app, quit it and remove it from Login Items in System Settings.",
        "Mostly sending" => "A backup or upload you started explains this. If you did not start one, look at which app sent it and when.",
        "Ad tracking" => "Many apps have a setting to limit ads or personalized ads. In a browser, a content blocker stops most of it.",
        "Usage tracking" => "Look in the app's settings for an option such as \"Share analytics\" or \"Usage data\" and turn it off.",
        "New today" => "Usually a new app or a new feature. Make sure you recognize the app that sent it.",
        _ => "",
    }
}

#[derive(Debug, Clone)]
pub struct Server {
    pub name: String,
    pub guessed: bool,
    pub company: String,
    pub country: Option<&'static str>,
    pub block_only: bool,
    pub known: bool,
    pub hop: Option<(Hop, String)>,
    pub network: Option<u32>,
    pub network_name: String,
    pub addresses: BTreeSet<String>,
    pub ports: BTreeSet<u16>,
    pub wires: BTreeSet<Wire>,
    pub kinds: BTreeSet<Kind>,
    pub senders: BTreeMap<(String, String), i64>,
    pub amount: Amount,
    pub first: Option<i64>,
    pub last: i64,
    pub reasons: Vec<Reason>,
    pub okay: bool,
}

impl Server {
    pub fn level(&self) -> Level {
        self.reasons.iter().map(|r| r.level).min().unwrap_or(Level::Clear)
    }

    pub fn open(&self) -> bool {
        self.wires.contains(&Wire::Plain) || self.wires.iter().all(|w| *w == Wire::Unseen) && self.ports.iter().any(|p| plain_port(*p).is_some())
    }
}

fn lists() -> &'static HashMap<String, Vec<String>> {
    static LISTS: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    LISTS.get_or_init(|| serde_json::from_str(include_str!("../data/questionable.json")).expect("questionable.json"))
}

fn listed(host: &str, list: &str) -> bool {
    lists()[list].iter().any(|d| host == d || host.strip_suffix(d.as_str()).is_some_and(|h| h.ends_with('.')))
}

pub fn drop_site(host: &str) -> bool {
    listed(host, "drop")
}

pub fn plain_port(port: u16) -> Option<&'static str> {
    Some(match port {
        80 | 8080 | 8000 | 8008 | 8888 => "plain web traffic",
        21 => "FTP file transfer",
        23 => "Telnet",
        25 => "plain email delivery",
        69 => "TFTP file transfer",
        110 => "plain email collection",
        143 => "plain email reading",
        389 => "plain directory lookups",
        1883 => "plain device messages",
        6667 => "plain chat (IRC)",
        _ => return None,
    })
}

const USUAL: [u16; 26] = [
    22, 25, 53, 80, 110, 123, 143, 443, 465, 500, 587, 853, 993, 995, 3478, 3479, 3480, 3481, 4500, 5222, 5223, 5228, 8080, 8443, 19302, 51820,
];

pub struct Evidence<'a> {
    pub traffic: &'a [(Bucket, Amount)],
    pub sends: &'a [Send],
    pub findings: &'a [Finding],
    pub apps: &'a HashMap<String, AppInfo>,
    pub first: &'a HashMap<String, i64>,
    pub okay: &'a HashSet<String>,
    pub names_on: bool,
    pub now: i64,
}

pub fn servers(e: &Evidence) -> Vec<Server> {
    let mut map: HashMap<String, Server> = HashMap::new();
    for (b, a) in e.traffic.iter().filter(|(b, a)| !b.lan && a.sent > 0) {
        let name = b.server().to_string();
        let s = map.entry(name.clone()).or_insert_with(|| Server {
            guessed: b.host.is_empty() && !b.likely.is_empty(),
            company: b.company.clone(),
            country: None,
            block_only: false,
            known: false,
            hop: None,
            network: None,
            network_name: String::new(),
            addresses: BTreeSet::new(),
            ports: BTreeSet::new(),
            wires: BTreeSet::new(),
            kinds: BTreeSet::new(),
            senders: BTreeMap::new(),
            amount: Amount::default(),
            first: e.first.get(&name).copied(),
            last: 0,
            reasons: vec![],
            okay: e.okay.contains(&name),
            name,
        });
        s.amount += *a;
        s.last = s.last.max(b.hour * 3600);
        if !b.address.is_empty() {
            s.addresses.insert(b.address.clone());
        }
        if b.port > 0 {
            s.ports.insert(b.port);
        }
        s.wires.insert(b.wire);
        s.kinds.insert(b.kind);
        *s.senders.entry((b.app.clone(), b.process.clone())).or_default() += a.sent;
    }
    let mut times: HashMap<&str, HashMap<&str, Vec<i64>>> = HashMap::new();
    for s in e.sends {
        times.entry(s.server()).or_default().entry(s.app.as_str()).or_default().push(s.at);
    }
    let mut found: HashMap<&str, Vec<&Finding>> = HashMap::new();
    for f in e.findings {
        found.entry(f.host.as_str()).or_default().push(f);
    }
    let mut out: Vec<Server> = map.into_values().collect();
    for s in out.iter_mut() {
        if let Some(n) = s.addresses.iter().filter_map(|a| a.parse().ok()).find_map(owners::network_of) {
            s.country = n.country;
            s.network = Some(n.number);
            s.network_name = n.name.clone();
        } else if let Some(c) = s.addresses.iter().filter_map(|a| a.parse().ok()).find_map(owners::block_country) {
            s.country = Some(c);
            s.block_only = true;
        }
        s.known = known(s);
        s.hop = hop(s, e);
        if let Some(apps) = times.get(s.name.as_str()) {
            s.last = apps.values().flatten().copied().max().unwrap_or(s.last);
        }
        s.reasons = reasons(s, e, times.get(s.name.as_str()), found.get(s.name.as_str()).map(Vec::as_slice).unwrap_or(&[]));
        s.reasons.sort_by_key(|r| r.level);
    }
    out.sort_by(|a, b| a.okay.cmp(&b.okay).then(a.level().cmp(&b.level())).then(b.amount.sent.cmp(&a.amount.sent)));
    out
}

const RENTABLE: [&str; 13] = [
    "Amazon Web Services", "Google Cloud", "Cloudflare", "Microsoft", "Akamai", "Fastly", "DigitalOcean", "Hetzner", "OVH", "Linode",
    "Vultr", "Oracle", "Alibaba Cloud",
];

fn known(s: &Server) -> bool {
    let named = !s.addresses.contains(&s.name);
    if named && (crate::classify::service_of(&s.name).is_some() || s.name.split(" or ").all(|h| crate::classify::service_of(h).is_some())) {
        return true;
    }
    crate::logos::company(&s.company, false).is_some() && !RENTABLE.contains(&s.company.as_str()) && s.network.is_some()
}

fn hop(s: &Server, e: &Evidence) -> Option<(Hop, String)> {
    if let Some((hop, name)) = s.network.and_then(vpn::network) {
        return Some((hop, name.to_string()));
    }
    if s.senders.keys().any(|(app, process)| {
        crate::tor::program(process) || e.apps.get(app).is_some_and(|a| a.bundle_id.as_deref() == Some("org.torproject.torbrowser"))
    }) {
        return Some((Hop::Tor, "the program sending it".into()));
    }
    if s.name == "mask.icloud.com" || s.name == "mask-h2.icloud.com" || s.senders.keys().any(|(_, p)| p == "networkserviceproxy") {
        return Some((Hop::Vpn, "iCloud Private Relay".into()));
    }
    s.ports.iter().find_map(|p| vpn::port(*p)).filter(|_| !s.known).map(|name| (if name == "Tor" { Hop::Tor } else { Hop::Vpn }, if name == "Tor" { "its port only, not confirmed".to_string() } else { name.to_string() }))
}

fn reasons(s: &Server, e: &Evidence, times: Option<&HashMap<&str, Vec<i64>>>, found: &[&Finding]) -> Vec<Reason> {
    let mut out = vec![];
    let mut add = |level, title: &str, detail: String| out.push(Reason { level, title: title.to_string(), detail, todo: todo(title) });
    let host = if s.addresses.contains(&s.name) { "" } else { s.name.as_str() };

    if s.wires.contains(&Wire::Plain) {
        let secrets: Vec<&str> = found
            .iter()
            .filter(|f| !f.encrypted)
            .filter_map(|f| What::from_id(&f.what))
            .filter(|w| w.serious() || matches!(w, What::Token | What::Cookie | What::Email))
            .map(What::label)
            .collect();
        match secrets.is_empty() {
            true if s.known => add(Level::Note, "Not encrypted", format!("This part of what goes to {} is not encrypted, so others on the network can read it. Nothing private was seen in it.", s.company)),
            true => add(Level::High, "Not encrypted", "trmbl saw data go to this server in the open. Anyone on the way, such as the Wi-Fi owner, can read it.".into()),
            false => add(Level::High, "Private data sent in the open", format!("Sent without encryption, and it contained: {}.", secrets.join(", ").to_lowercase())),
        }
    } else if s.wires.iter().all(|w| *w == Wire::Unseen) {
        if let Some(what) = s.ports.iter().find_map(|p| plain_port(*p)) {
            let level = if s.known { Level::Note } else { Level::Look };
            add(level, "Probably not encrypted", format!("It uses a connection type meant for {what}, which is normally readable by anyone on the way. Turn on site names to confirm."));
        }
    }
    if s.wires.contains(&Wire::OldTls) {
        add(Level::Look, "Outdated encryption", "The app offered only an old kind of encryption that is no longer considered safe.".into());
    }
    if !host.is_empty() && !s.guessed {
        if listed(host, "drop") {
            add(Level::High, "A drop-off site", "This is a service for dropping data or files that anyone can create, with no company account behind it. It is fine if you used it on purpose.".into());
        }
        if listed(host, "tunnel") {
            add(Level::High, "A tunnel to someone's own computer", "This service forwards data to a computer that could belong to anyone. Developers use it for testing.".into());
        }
        if listed(host, "dynamic") {
            add(Level::Look, "A home or temporary server", "This kind of name usually points to a personal or short-lived server, not a company.".into());
        }
        if host.split('.').any(|p| p.starts_with("xn--")) {
            add(Level::Look, "A name with special letters", "Names like this can be made to look like a well-known site.".into());
        }
    }
    if let Some((hop, name)) = &s.hop {
        match hop {
            Hop::Tor => {
                let chosen = s.senders.keys().any(|(app, _)| crate::tor::chosen(e.apps.get(app)));
                let disguised = s.senders.keys().any(|(_, p)| crate::tor::disguise(p));
                let what = if disguised { "It is disguised to look like ordinary traffic." } else { "It is the first stop in a chain of Tor relays." };
                let level = if chosen { Level::Note } else { Level::Look };
                add(level, "Tor", format!("Part of the Tor network, known by {name}. {what} Where the traffic ends up cannot be seen from here."));
            }
            Hop::Vpn if name == "iCloud Private Relay" => add(Level::Note, "Private Relay", "Apple's relay hides your address from the sites you visit in Safari.".into()),
            Hop::Vpn => add(Level::Look, "VPN or proxy", format!("This looks like a VPN or proxy server ({name}). What goes through it continues to other servers that cannot be seen from here.")),
            Hop::Rented => add(Level::Note, "Often used by VPNs", format!("{name} rents servers to many VPN services, and to ordinary companies too.")),
        }
    }
    let address_only = host.is_empty() && !s.addresses.is_empty();
    if address_only && s.network.is_none() {
        let place = match s.country {
            Some(c) => format!("No company is listed as running this address. It belongs to a block of addresses given out in {c}."),
            None => "No company or country is listed for this address.".to_string(),
        };
        add(Level::Look, "Nobody is listed as the owner", place);
    }
    if s.known {
    } else if address_only && e.names_on && s.wires.contains(&Wire::Other) {
        add(Level::Look, "Hides its name", "The app connected straight to a number instead of a named site, with its own private way of talking. Messaging apps often do this.".into());
    } else if address_only && e.names_on && s.wires.contains(&Wire::Tls) {
        add(Level::Look, "Gave no name", "The connection was encrypted, but the app did not say which site it wanted.".into());
    }
    let odd: Vec<String> = s.ports.iter().filter(|p| !USUAL.contains(p) && plain_port(**p).is_none() && **p < 49152).map(u16::to_string).collect();
    if !odd.is_empty() && !s.known && s.hop.is_none() && !s.wires.contains(&Wire::Quic) {
        add(Level::Note, "Unusual door", format!("It used port {}, which ordinary websites do not use.", odd.join(", ")));
    }
    for (app, process) in s.senders.keys() {
        let Some(info) = e.apps.get(app) else { continue };
        let path = info.path.as_str();
        let temp = ["/tmp/", "/private/tmp/", "/var/tmp/", "/private/var/tmp/"].iter().any(|t| path.starts_with(t)) || path.contains("/Downloads/");
        let stranger = matches!(info.signer, Signer::Unsigned | Signer::AdHoc);
        if temp && stranger {
            add(Level::High, "Sent by a program in a temporary place", format!("{process} runs from {path} and no known developer signed it."));
        } else if info.signer == Signer::Unsigned {
            add(Level::Look, "Sent by an unsigned program", format!("No developer put their name on {process}, so macOS cannot tell who made it."));
        } else if info.signer == Signer::AdHoc && info.class == AppClass::App {
            add(Level::Note, "Sent by an app from no known developer", format!("{process} has no developer identity. Apps you build yourself look like this too."));
        }
    }
    if let Some(apps) = times {
        for (app, at) in apps {
            if let Some(every) = beat(at) {
                let who = e.apps.get(*app).map(|a| a.name.clone()).unwrap_or_else(|| app.to_string());
                add(Level::Note, "Checks in on a timer", format!("{who} contacted it about every {}, {} times in this period.", span(every), at.len()));
            }
        }
    }
    if !s.known && s.amount.sent > 10_000_000 && s.amount.sent > s.amount.received.saturating_mul(5) {
        add(Level::Look, "Mostly sending", "Far more went out to this server than came back.".into());
    }
    if s.kinds.contains(&Kind::Ads) {
        add(Level::Note, "Ad tracking", "This server belongs to an advertising service.".into());
    }
    if s.kinds.contains(&Kind::Analytics) {
        add(Level::Note, "Usage tracking", "This server collects what people do inside apps and sites.".into());
    }
    if s.first.is_some_and(|f| e.now - f < 86400) && e.first.values().any(|f| e.now - f > 2 * 86400) {
        add(Level::Note, "New today", "Nothing on this Mac contacted it before, while trmbl was open.".into());
    }
    out.sort_by_key(|r| r.level);
    out.dedup();
    out
}

#[cfg(test)]
#[test]
fn every_concern_says_what_to_do() {
    let src = include_str!("risk.rs");
    let body = &src[src.find("fn reasons(").unwrap()..src.find("pub fn beat(").unwrap()];
    let quiet = ["Private Relay", "Often used by VPNs"];
    for part in body.split("add(").skip(1) {
        let Some(title) = part.split('"').nth(1) else { continue };
        if !quiet.contains(&title) {
            assert!(!todo(title).is_empty(), "no advice for {title:?}");
        }
    }
}

pub fn beat(at: &[i64]) -> Option<i64> {
    let mut at = at.to_vec();
    at.sort_unstable();
    at.dedup();
    if at.len() < 8 {
        return None;
    }
    let gaps: Vec<f64> = at.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
    if mean < 20.0 {
        return None;
    }
    let spread = (gaps.iter().map(|g| (g - mean).powi(2)).sum::<f64>() / gaps.len() as f64).sqrt();
    (spread / mean < 0.2).then_some(mean.round() as i64)
}

pub fn span(seconds: i64) -> String {
    match seconds {
        s if s < 90 => format!("{s} seconds"),
        s if s < 5400 => format!("{} minutes", (s as f64 / 60.0).round()),
        s => format!("{} hours", (s as f64 / 3600.0).round()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::Basis;

    fn bucket(host: &str, address: &str, port: u16, wire: Wire) -> (Bucket, Amount) {
        (
            Bucket {
                hour: 1,
                app: "app".into(),
                process: "proc".into(),
                company: "c".into(),
                host: host.into(),
                likely: String::new(),
                address: address.into(),
                port,
                udp: false,
                kind: Kind::Web,
                basis: Basis::Name,
                wire,
                lan: false,
            },
            Amount { sent: 100, received: 100, connections: 1 },
        )
    }

    fn judge_with(traffic: Vec<(Bucket, Amount)>, findings: Vec<Finding>, signer: Signer, path: &str) -> Vec<Server> {
        let app = AppInfo { id: "app".into(), name: "App".into(), class: AppClass::Tool, path: path.into(), bundle_id: None, via: None, signer, agent: None };
        let apps = HashMap::from([("app".to_string(), app)]);
        let (first, okay) = (HashMap::new(), HashSet::new());
        servers(&Evidence { traffic: &traffic, sends: &[], findings: &findings, apps: &apps, first: &first, okay: &okay, names_on: true, now: 0 })
    }

    fn judge(host: &str, address: &str, port: u16, wire: Wire) -> Server {
        judge_with(vec![bucket(host, address, port, wire)], vec![], Signer::Apple, "/usr/bin/x").remove(0)
    }

    #[test]
    fn plain_traffic_is_high_risk_only_when_seen() {
        assert_eq!(judge("a.sample.test", "8.8.8.8", 80, Wire::Plain).level(), Level::High);
        assert_eq!(judge("a.sample.test", "8.8.8.8", 80, Wire::Unseen).level(), Level::Look);
        assert!(judge("a.sample.test", "8.8.8.8", 80, Wire::Unseen).open());
        assert_eq!(judge("a.sample.test", "8.8.8.8", 443, Wire::Tls).level(), Level::Clear);
        assert!(!judge("a.sample.test", "8.8.8.8", 443, Wire::Tls).open());
        assert_eq!(judge("a.sample.test", "8.8.8.8", 443, Wire::OldTls).level(), Level::Look);
    }

    #[test]
    fn private_data_in_the_open_is_named() {
        let f = Finding {
            at: 0,
            app: "app".into(),
            host: "a.sample.test".into(),
            company: "c".into(),
            what: What::Password.id(),
            place: "p".into(),
            yours: false,
            encrypted: false,
            times: 1,
        };
        let s = judge_with(vec![bucket("a.sample.test", "8.8.8.8", 80, Wire::Plain)], vec![f], Signer::Apple, "/x").remove(0);
        assert!(s.reasons[0].detail.contains("a password"));
    }

    #[test]
    fn drop_sites_tunnels_and_home_servers_are_flagged_by_name() {
        assert_eq!(judge("abc.ngrok.io", "8.8.8.8", 443, Wire::Tls).level(), Level::High);
        assert_eq!(judge("webhook.site", "8.8.8.8", 443, Wire::Tls).level(), Level::High);
        assert_eq!(judge("me.duckdns.org", "8.8.8.8", 443, Wire::Tls).level(), Level::Look);
        assert_eq!(judge("notngrok.io", "8.8.8.8", 443, Wire::Tls).level(), Level::Clear);
    }

    #[test]
    fn ownerless_and_nameless_addresses_stand_out() {
        let s = judge("", "153.52.255.89", 443, Wire::Unseen);
        assert!(s.block_only && s.country.is_some());
        assert!(s.reasons.iter().any(|r| r.title.starts_with("Nobody") && r.detail.contains(s.country.unwrap())));
        assert!(judge("", "5.9.0.1", 443, Wire::Tls).reasons.iter().any(|r| r.title == "Gave no name"));
        assert!(judge("", "5.9.0.1", 5222, Wire::Other).reasons.iter().any(|r| r.title == "Hides its name"));
        assert!(judge("a.sample.test", "8.8.8.8", 9443, Wire::Tls).reasons.iter().any(|r| r.title == "Unusual door"));
    }

    #[test]
    fn a_company_everyone_knows_is_not_questioned() {
        let of = |address: &str, port, wire, company: &str| {
            let mut t = bucket("", address, port, wire);
            t.0.company = company.into();
            judge_with(vec![t], vec![], Signer::Apple, "/usr/libexec/x").remove(0)
        };
        assert!(of("17.253.144.10", 80, Wire::Unseen, "Apple").level() >= Level::Note);
        assert!(of("17.253.144.10", 5223, Wire::Other, "Apple").level() == Level::Clear);
        assert!(of("17.253.144.10", 80, Wire::Plain, "Apple").level() == Level::Note);
        assert!(!of("3.6.10.1", 443, Wire::Tls, "Amazon Web Services").known);
        assert!(judge("www.icloud.com", "17.253.144.10", 443, Wire::Tls).known);
    }

    #[test]
    fn vpn_and_tor_servers_are_named() {
        let s = judge("", "5.9.0.1", 51820, Wire::Other);
        assert_eq!(s.hop, Some((Hop::Vpn, "WireGuard".into())));
        assert!(s.reasons.iter().any(|r| r.title == "VPN or proxy"));
        assert_eq!(judge("", "5.9.0.1", 9001, Wire::Tls).hop.unwrap().0, Hop::Tor);
        assert_eq!(judge("mask.icloud.com", "17.253.144.10", 443, Wire::Quic).level(), Level::Note);
    }

    #[test]
    fn unsigned_programs_in_temporary_places_are_high_risk() {
        let t = || vec![bucket("a.sample.test", "8.8.8.8", 443, Wire::Tls)];
        assert_eq!(judge_with(t(), vec![], Signer::Unsigned, "/private/tmp/x")[0].level(), Level::High);
        assert_eq!(judge_with(t(), vec![], Signer::Unsigned, "/usr/local/bin/x")[0].level(), Level::Look);
        assert_eq!(judge_with(t(), vec![], Signer::Team("T".into()), "/private/tmp/x")[0].level(), Level::Clear);
    }

    #[test]
    fn steady_timers_are_noticed_and_bursts_are_not() {
        let steady: Vec<i64> = (0..10).map(|i| i * 60 + (i % 2)).collect();
        assert_eq!(beat(&steady), Some(60));
        assert_eq!(beat(&[0, 1, 2, 300, 301, 900, 2000, 2001, 9000]), None);
        assert_eq!(beat(&[0, 60, 120]), None);
    }
}
