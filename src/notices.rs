use crate::risk::Level;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Area {
    Network,
    Mac,
}

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Area::Network => "network",
            Area::Mac => "mac",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "mac" => Area::Mac,
            _ => Area::Network,
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            Area::Network => "On your network",
            Area::Mac => "On this Mac",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub key: String,
    pub area: Area,
    pub level: Level,
    pub title: String,
    pub detail: String,
    pub todo: String,
    pub first: i64,
    pub last: i64,
    pub okay: bool,
}

impl Notice {
    pub fn new(key: impl Into<String>, area: Area, level: Level, title: impl Into<String>, detail: impl Into<String>, todo: impl Into<String>, at: i64) -> Self {
        Self { key: key.into(), area, level, title: title.into(), detail: detail.into(), todo: todo.into(), first: at, last: at, okay: false }
    }

    pub fn stands_out(&self) -> bool {
        !self.okay && self.level <= Level::Look
    }
}

pub fn level_name(level: Level) -> &'static str {
    match level {
        Level::High => "high",
        Level::Look => "look",
        Level::Note => "note",
        Level::Clear => "clear",
    }
}

pub fn level_from(name: &str) -> Level {
    match name {
        "high" => Level::High,
        "look" => Level::Look,
        "note" => Level::Note,
        _ => Level::Clear,
    }
}

pub fn merge(list: &mut Vec<Notice>, n: Notice) -> bool {
    let fresh = !list.iter().any(|x| x.key == n.key);
    match list.iter_mut().find(|x| x.key == n.key) {
        Some(old) => {
            old.level = n.level;
            old.title = n.title;
            old.detail = n.detail;
            old.todo = n.todo;
            old.last = old.last.max(n.last);
            old.first = old.first.min(n.first);
        }
        None => list.push(n),
    }
    order(list);
    fresh
}

pub fn order(list: &mut [Notice]) {
    list.sort_by(|a, b| a.level.cmp(&b.level).then(b.last.cmp(&a.last)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_updates_in_place_and_keeps_when_it_was_first_seen() {
        let mut list = vec![];
        merge(&mut list, Notice::new("dns", Area::Network, Level::Look, "DNS changed", "a", "", 100));
        merge(&mut list, Notice::new("router", Area::Network, Level::High, "Router changed", "b", "", 150));
        merge(&mut list, Notice::new("dns", Area::Network, Level::Look, "DNS changed", "c", "", 200));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].key, "router");
        let dns = list.iter().find(|n| n.key == "dns").unwrap();
        assert_eq!((dns.first, dns.last, dns.detail.as_str()), (100, 200, "c"));
    }

    #[test]
    fn names_round_trip() {
        for l in [Level::High, Level::Look, Level::Note, Level::Clear] {
            assert_eq!(level_from(level_name(l)), l);
        }
        for a in [Area::Network, Area::Mac] {
            assert_eq!(Area::from_name(a.name()), a);
        }
    }
}
