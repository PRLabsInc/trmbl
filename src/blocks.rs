use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::Path;

pub const MOST: usize = 150_000;
const MOST_NAMES: usize = 200;
const SETTLES: i64 = 45;
const FRESH: i64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum Block {
    Server(String),
    Company(String),
    Country(String),
    List(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocks {
    pub on: BTreeSet<Block>,
    pub profiles: BTreeMap<String, BTreeSet<Block>>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub server: String,
    pub company: String,
    pub address: String,
    pub list: String,
}

pub const LISTS: [&str; 2] = ["trackers", "drop"];

pub fn list_name(list: &str) -> &'static str {
    match list {
        "trackers" => "Trackers and ads",
        "drop" => "Drop-off sites",
        _ => "List",
    }
}

pub fn list_about(list: &str) -> &'static str {
    match list {
        "trackers" => "Servers trmbl recognizes as usage tracking or ad tracking.",
        "drop" => "Services for dropping data or files that anyone can set up, with no company account behind them.",
        _ => "",
    }
}

pub fn on_list(list: &str, sent: &Sent, drop: &dyn Fn(&str) -> bool) -> bool {
    if !sent.named {
        return false;
    }
    match list {
        "trackers" => sent.basis == crate::kinds::Basis::Name.id() && (sent.kind == crate::kinds::Kind::Ads.id() || sent.kind == crate::kinds::Kind::Analytics.id()),
        "drop" => lookups(&sent.server).iter().any(|h| drop(h)),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub server: String,
    pub company: String,
    pub address: String,
    pub kind: String,
    pub basis: String,
    pub named: bool,
    pub last: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cover {
    pub keep: Vec<(String, Sent)>,
    pub shared: BTreeSet<(String, String)>,
}

impl Cover {
    pub fn servers(&self, list: &str) -> usize {
        self.keep.iter().filter(|(l, _)| l == list).map(|(_, s)| s.server.as_str()).collect::<BTreeSet<_>>().len()
    }

    pub fn addresses(&self, list: &str) -> usize {
        self.keep.iter().filter(|(l, _)| l == list).map(|(_, s)| s.address.as_str()).collect::<BTreeSet<_>>().len()
    }

    pub fn has(&self, list: &str, server: &str) -> bool {
        self.keep.iter().any(|(l, s)| l == list && s.server == server)
    }

    pub fn left_alone(&self, list: &str) -> usize {
        self.shared.iter().filter(|(l, _)| l == list).count()
    }
}

pub fn cover(rows: &[Sent]) -> Cover {
    cover_with(rows, &crate::risk::drop_site)
}

pub fn cover_with(rows: &[Sent], drop: &dyn Fn(&str) -> bool) -> Cover {
    let mut out = Cover::default();
    for list in LISTS {
        let mixed: BTreeSet<&str> = rows.iter().filter(|r| !on_list(list, r, drop)).map(|r| r.address.as_str()).collect();
        for r in rows.iter().filter(|r| on_list(list, r, drop)) {
            match mixed.contains(r.address.as_str()) {
                true => out.shared.insert((list.to_string(), r.address.clone())),
                false => {
                    out.keep.push((list.to_string(), r.clone()));
                    true
                }
            };
        }
    }
    out
}

impl Block {
    pub fn name(&self) -> &str {
        match self {
            Block::Server(n) | Block::Company(n) | Block::Country(n) | Block::List(n) => n,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Block::Country(c) => format!("{} {c}", crate::owners::flag(c)),
            Block::List(l) => list_name(l).to_string(),
            other => other.name().to_string(),
        }
    }

    pub fn what(&self) -> &'static str {
        match self {
            Block::Server(_) => "Server",
            Block::Company(_) => "Company",
            Block::Country(_) => "Country",
            Block::List(_) => "List",
        }
    }

    pub fn covers(&self, server: &str, company: &str, country: Option<&str>) -> bool {
        match self {
            Block::Server(n) => n == server,
            Block::Company(c) => !c.is_empty() && c == company,
            Block::Country(c) => country == Some(c.as_str()),
            Block::List(_) => false,
        }
    }
}

pub fn country_of(ip: IpAddr) -> Option<&'static str> {
    crate::owners::network_of(ip).and_then(|n| n.country).or_else(|| crate::owners::block_country(ip))
}

pub fn spared(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_multicast() || a.is_broadcast() || a.is_unspecified() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            a.is_loopback() || a.is_multicast() || a.is_unspecified() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

fn country(name: &str) -> Vec<IpNet> {
    static KEPT: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<IpNet>>>> = std::sync::OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some(n) = kept.lock().ok().and_then(|k| k.get(name).cloned()) {
        return n;
    }
    let made = crate::owners::country_nets(name);
    if let Ok(mut k) = kept.lock() {
        k.insert(name.to_string(), made.clone());
    }
    made
}

pub fn nets(on: &BTreeSet<Block>, seen: &[Seen]) -> Vec<IpNet> {
    let mut hosts: Vec<IpNet> = vec![];
    for s in seen {
        let Ok(ip) = s.address.parse::<IpAddr>() else { continue };
        let ip = ip.to_canonical();
        if spared(ip) {
            continue;
        }
        let country = country_of(ip);
        let listed = !s.list.is_empty() && on.contains(&Block::List(s.list.clone()));
        if listed || on.iter().any(|b| !matches!(b, Block::Country(_)) && b.covers(&s.server, &s.company, country)) {
            hosts.push(IpNet::from(ip));
        }
    }
    let mut wide: Vec<IpNet> = vec![];
    for b in on {
        if let Block::Country(c) = b {
            wide.extend(country(c).into_iter().filter(|n| !spared(n.network())));
        }
    }
    let hosts = IpNet::aggregate(&hosts);
    let wide = IpNet::aggregate(&wide);
    let have: BTreeSet<IpNet> = hosts.iter().copied().collect();
    let mut out = hosts;
    out.extend(wide.into_iter().filter(|w| !have.contains(w)));
    out
}

pub fn too_many(nets: &[IpNet]) -> bool {
    nets.len() > MOST
}

pub fn text(nets: &[IpNet]) -> String {
    nets.iter().take(MOST).map(|n| match n {
        IpNet::V4(v) if v.prefix_len() == 32 => v.addr().to_string(),
        IpNet::V6(v) if v.prefix_len() == 128 => v.addr().to_string(),
        other => other.to_string(),
    }).collect::<Vec<_>>().join("\n")
}

pub fn file(dir: &Path) -> std::path::PathBuf {
    dir.join("blocks.txt")
}

pub fn write(dir: &Path, body: &str) -> std::io::Result<bool> {
    let path = file(dir);
    let body = if body.is_empty() { String::new() } else { format!("{body}\n") };
    if std::fs::read_to_string(&path).is_ok_and(|old| old == body) {
        return Ok(false);
    }
    let tmp = dir.join("blocks.part");
    std::fs::write(&tmp, &body)?;
    std::fs::rename(&tmp, &path)?;
    Ok(true)
}

pub fn names_to_look_up(on: &BTreeSet<Block>, seen: &[Seen]) -> Vec<String> {
    let picked = on.iter().filter_map(|b| match b {
        Block::Server(n) => Some(n.as_str()),
        _ => None,
    });
    let kept = seen.iter().filter(|s| on.iter().any(|b| b.covers(&s.server, &s.company, None))).map(|s| s.server.as_str());
    let mut out: Vec<String> = vec![];
    for name in picked.chain(kept) {
        if !out.iter().any(|o| o == name) && !lookups(name).is_empty() {
            out.push(name.to_string());
        }
    }
    out.truncate(MOST_NAMES);
    out
}

pub fn lookups(server: &str) -> Vec<String> {
    server
        .split(" or ")
        .filter_map(crate::capture::packets::clean_host)
        .filter(|h| h.contains('.') && h.parse::<IpAddr>().is_err())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Firewall {
    pub at: i64,
    pub wanted: usize,
    pub held: usize,
}

impl Firewall {
    pub fn read(text: &str, at: i64) -> Option<Self> {
        let mut words = text.lines().find_map(|l| l.strip_prefix("pf "))?.split_whitespace();
        Some(Self { at, wanted: words.next()?.parse().ok()?, held: words.next()?.parse().ok()? })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wall {
    pub wanted: usize,
    pub counts: BTreeMap<Block, usize>,
    pub changed: i64,
    pub firewall: Option<Firewall>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Empty,
    Checking,
    Holding,
    Silent,
    Failing,
}

impl Wall {
    pub fn hold(&self, now: i64) -> Hold {
        let settled = now - self.changed > SETTLES;
        match self.firewall.filter(|f| now - f.at <= FRESH) {
            _ if self.wanted == 0 => Hold::Empty,
            Some(f) if f.wanted == self.wanted && f.held >= self.wanted => Hold::Holding,
            Some(_) if settled => Hold::Failing,
            None if settled => Hold::Silent,
            _ => Hold::Checking,
        }
    }
}

impl Blocks {
    pub fn chosen(&self) -> BTreeSet<Block> {
        self.on.iter().chain(self.profiles.values().flatten()).filter(|b| !matches!(b, Block::Country(_))).cloned().collect()
    }

    pub fn toggle(&mut self, b: Block) -> bool {
        let now = !self.on.remove(&b);
        if now {
            self.on.insert(b);
        }
        if let Some(p) = self.profile.clone() {
            self.profiles.insert(p, self.on.clone());
        }
        now
    }

    pub fn save_as(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.profiles.insert(name.clone(), self.on.clone());
        self.profile = Some(name);
    }

    pub fn switch(&mut self, name: Option<&str>) {
        match name.and_then(|n| self.profiles.get(n).map(|set| (n, set.clone()))) {
            Some((n, set)) => {
                self.on = set;
                self.profile = Some(n.to_string());
            }
            None => {
                self.on.clear();
                self.profile = None;
            }
        }
    }

    pub fn forget(&mut self, name: &str) {
        self.profiles.remove(name);
        if self.profile.as_deref() == Some(name) {
            self.profile = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(server: &str, company: &str, address: &str) -> Seen {
        Seen { server: server.into(), company: company.into(), address: address.into(), list: String::new() }
    }

    #[test]
    fn blocks_turn_into_addresses_and_never_touch_the_local_network() {
        let list = vec![
            seen("a.example", "Alpha", "203.0.113.5"),
            seen("a.example", "Alpha", "203.0.113.6"),
            seen("b.example", "Beta", "198.51.100.9"),
            seen("c.example", "Alpha", "2001:db8::7"),
            seen("lan.example", "Alpha", "192.168.1.20"),
            seen("cgnat.example", "Alpha", "100.100.1.1"),
            seen("mapped.example", "Gamma", "::ffff:198.51.100.44"),
        ];
        let only = |b: Block| BTreeSet::from([b]);
        assert_eq!(text(&nets(&only(Block::Server("b.example".into())), &list)), "198.51.100.9");
        let alpha = text(&nets(&only(Block::Company("Alpha".into())), &list));
        assert_eq!(alpha, "203.0.113.5\n203.0.113.6\n2001:db8::7");
        assert!(!alpha.contains("192.168") && !alpha.contains("100.100"), "{alpha}");
        assert_eq!(text(&nets(&only(Block::Server("mapped.example".into())), &list)), "198.51.100.44");
        assert!(nets(&BTreeSet::new(), &list).is_empty());
        assert!(nets(&only(Block::Company(String::new())), &[seen("x", "", "203.0.113.1")]).is_empty());
        let ireland = nets(&only(Block::Country("Ireland".into())), &[]);
        assert!(ireland.len() > 50 && !too_many(&ireland), "{}", ireland.len());
        assert!(spared("fe80::1".parse().unwrap()) && spared("fd00::1".parse().unwrap()) && !spared("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn looks_up_the_names_behind_server_and_company_blocks() {
        let list = vec![seen("a.example", "Alpha", "203.0.113.5"), seen("203.0.113.6", "Alpha", "203.0.113.6"), seen("b.example", "Beta", "203.0.113.7")];
        let on = BTreeSet::from([Block::Server("c.example or d.example".into()), Block::Company("Alpha".into()), Block::Country("Ireland".into())]);
        assert_eq!(names_to_look_up(&on, &list), ["c.example or d.example", "a.example"]);
        assert_eq!(lookups("c.example or d.example"), ["c.example", "d.example"]);
        assert!(lookups("Many addresses at once").is_empty() && lookups("2001:db8::7").is_empty());
    }

    #[test]
    fn a_block_counts_as_on_only_when_the_firewall_says_so() {
        let wall = |wanted, firewall| Wall { wanted, firewall, changed: 1000, counts: BTreeMap::new() };
        let says = |text| Firewall::read(text, 1100);
        assert_eq!(says("a\n---\nb\n---\npf 3 2\n"), Some(Firewall { at: 1100, wanted: 3, held: 2 }));
        assert_eq!(says("a\n---\nb\n"), None);
        assert_eq!(wall(0, None).hold(1100), Hold::Empty);
        assert_eq!(wall(3, says("pf 3 3")).hold(1100), Hold::Holding);
        assert_eq!(wall(3, says("pf 3 2")).hold(1100), Hold::Failing);
        assert_eq!(wall(4, says("pf 3 3")).hold(1100), Hold::Failing);
        assert_eq!(wall(4, says("pf 3 3")).hold(1040), Hold::Checking);
        assert_eq!(wall(3, None).hold(1040), Hold::Checking);
        assert_eq!(wall(3, says("pf 3 3")).hold(1200), Hold::Silent);
    }

    #[test]
    fn the_file_is_written_only_when_it_changes() {
        let dir = std::env::temp_dir().join(format!("trmbl-blocks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(write(&dir, "203.0.113.5").unwrap());
        assert!(!write(&dir, "203.0.113.5").unwrap());
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), "203.0.113.5\n");
        assert!(write(&dir, "").unwrap());
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn profiles_keep_their_own_sets() {
        let mut b = Blocks::default();
        assert!(b.toggle(Block::Server("a".into())));
        b.save_as("Work");
        b.toggle(Block::Country("Germany".into()));
        assert_eq!(b.profiles["Work"].len(), 2);
        b.switch(None);
        assert!(b.on.is_empty() && b.profile.is_none());
        b.toggle(Block::Server("z".into()));
        b.save_as("Home");
        b.switch(Some("Work"));
        assert_eq!((b.on.len(), b.profile.as_deref()), (2, Some("Work")));
        assert!(!b.toggle(Block::Server("a".into())));
        assert_eq!(b.profiles["Work"].len(), 1);
        b.forget("Work");
        assert!(b.profile.is_none() && b.profiles.len() == 1);
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Blocks>(&json).unwrap(), b);
    }

    fn sent(server: &str, address: &str, kind: &str) -> Sent {
        Sent { server: server.into(), company: String::new(), address: address.into(), kind: kind.into(), basis: "name".into(), named: true, last: 0 }
    }

    #[test]
    fn a_list_leaves_alone_any_address_something_else_also_uses() {
        let rows = [
            sent("ads.pixmoth.example", "203.0.113.20", "ads"),
            sent("ads.pixmoth.example", "203.0.113.21", "ads"),
            sent("shop.pixmoth.example", "203.0.113.21", "web"),
            sent("count.pixmoth.example", "203.0.113.22", "analytics"),
            sent("files.dropmitten.example", "203.0.113.30", "web"),
            sent("mail.example", "203.0.113.40", "mail"),
            Sent { named: false, ..sent("ads.guessed.example", "203.0.113.50", "ads") },
            Sent { basis: "app".into(), ..sent("count.guessed.example", "203.0.113.51", "analytics") },
            Sent { named: false, ..sent("files.dropmitten.example", "203.0.113.52", "web") },
        ];
        let c = cover_with(&rows, &|h| h.ends_with("dropmitten.example"));
        assert_eq!((c.servers("trackers"), c.addresses("trackers"), c.left_alone("trackers")), (2, 2, 1));
        assert_eq!((c.servers("drop"), c.addresses("drop"), c.left_alone("drop")), (1, 1, 0));
        assert!(c.shared.contains(&("trackers".into(), "203.0.113.21".into())));
        assert!(c.keep.iter().all(|(_, s)| s.address != "203.0.113.21" && s.address != "203.0.113.40"));
        assert!(c.keep.iter().all(|(_, s)| !["203.0.113.50", "203.0.113.51", "203.0.113.52"].contains(&s.address.as_str())));
        assert!(c.has("trackers", "ads.pixmoth.example") && !c.has("trackers", "ads.guessed.example"));
    }

    #[test]
    fn a_list_blocks_its_addresses_only_while_it_is_on_and_is_never_looked_up() {
        let listed = Seen { server: "ads.pixmoth.example".into(), company: "Pixmoth".into(), address: "203.0.113.20".into(), list: "trackers".into() };
        let on = BTreeSet::from([Block::List("trackers".into())]);
        assert_eq!(text(&nets(&on, &[listed.clone()])), "203.0.113.20");
        assert!(nets(&BTreeSet::from([Block::List("drop".into())]), &[listed.clone()]).is_empty());
        assert!(names_to_look_up(&on, &[listed]).is_empty());
        assert!(LISTS.iter().all(|l| list_name(l) != "List" && !list_about(l).is_empty()));
    }
}
