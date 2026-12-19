use std::net::IpAddr;
use std::sync::OnceLock;

struct Ranges<T> {
    starts: Vec<T>,
    ends: Vec<T>,
    owners: Vec<u32>,
}

impl<T: Copy + Ord> Ranges<T> {
    fn find(&self, ip: T) -> Option<u32> {
        let after = self.starts.partition_point(|s| *s <= ip);
        let i = after.checked_sub(1)?;
        (ip <= self.ends[i]).then(|| self.owners[i])
    }
}

pub struct Network {
    pub number: u32,
    pub country: Option<&'static str>,
    pub name: String,
}

struct Owners {
    networks: Vec<Network>,
    v4: Ranges<u32>,
    v6: Ranges<u128>,
}

fn owners() -> &'static Owners {
    static OWNERS: OnceLock<Owners> = OnceLock::new();
    OWNERS.get_or_init(|| {
        let data = zstd::stream::decode_all(&include_bytes!("../data/owners.bin.zst")[..]).expect("owners");
        unpack(&data)
    })
}

fn unpack(data: &[u8]) -> Owners {
    let mut at = 0;
    let mut take = |n: usize| {
        let part = &data[at..at + n];
        at += n;
        part
    };
    let number = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("number")) as usize;
    let (names, v4, v6) = (number(take(4)), number(take(4)), number(take(4)));
    let networks = (0..names)
        .map(|_| {
            let number = number(take(4)) as u32;
            let code = String::from_utf8_lossy(take(2)).into_owned();
            let country = country_name(&code);
            let len = take(1)[0] as usize;
            Network { number, country, name: String::from_utf8_lossy(take(len)).into_owned() }
        })
        .collect();
    let mut four = || -> Vec<u32> {
        take(v4 * 4).chunks_exact(4).map(|b| u32::from_be_bytes(b.try_into().expect("v4"))).collect()
    };
    let (starts4, ends4) = (four(), four());
    let mut index = |n: usize| -> Vec<u32> {
        take(n * 4).chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("owner"))).collect()
    };
    let owners4 = index(v4);
    let mut six = || -> Vec<u128> {
        take(v6 * 16).chunks_exact(16).map(|b| u128::from_be_bytes(b.try_into().expect("v6"))).collect()
    };
    let (starts6, ends6) = (six(), six());
    let owners6 = take(v6 * 4).chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("owner"))).collect();
    Owners {
        networks,
        v4: Ranges { starts: starts4, ends: ends4, owners: owners4 },
        v6: Ranges { starts: starts6, ends: ends6, owners: owners6 },
    }
}

pub fn network_of(ip: IpAddr) -> Option<&'static Network> {
    let all = owners();
    let found = match ip.to_canonical() {
        IpAddr::V4(v4) => all.v4.find(u32::from(v4)),
        IpAddr::V6(v6) => all.v6.find(u128::from(v6)),
    }?;
    all.networks.get(found as usize)
}

pub fn country_nets(country: &str) -> Vec<ipnet::IpNet> {
    let all = owners();
    let picked = |owner: &u32| all.networks.get(*owner as usize).is_some_and(|n| n.country == Some(country));
    let mut out: Vec<ipnet::IpNet> = vec![];
    for i in 0..all.v4.starts.len() {
        if picked(&all.v4.owners[i]) {
            let (a, b) = (std::net::Ipv4Addr::from(all.v4.starts[i]), std::net::Ipv4Addr::from(all.v4.ends[i]));
            out.extend(ipnet::Ipv4Subnets::new(a, b, 0).map(ipnet::IpNet::V4));
        }
    }
    for i in 0..all.v6.starts.len() {
        if picked(&all.v6.owners[i]) {
            let (a, b) = (std::net::Ipv6Addr::from(all.v6.starts[i]), std::net::Ipv6Addr::from(all.v6.ends[i]));
            out.extend(ipnet::Ipv6Subnets::new(a, b, 0).map(ipnet::IpNet::V6));
        }
    }
    ipnet::IpNet::aggregate(&out)
}

pub fn block_country(ip: IpAddr) -> Option<&'static str> {
    country_name(iptocc::country_code(ip.to_canonical())?)
}

pub fn flag(country: &str) -> String {
    static CODES: OnceLock<std::collections::HashMap<String, String>> = OnceLock::new();
    let codes = CODES.get_or_init(|| {
        let raw: std::collections::HashMap<String, String> = serde_json::from_str(include_str!("../data/countries.json")).expect("countries.json");
        raw.into_iter().map(|(code, name)| (name, code)).collect()
    });
    match codes.get(country) {
        Some(code) => code.chars().filter_map(|c| char::from_u32(0x1f1e6 + (c as u32).checked_sub('A' as u32)?)).collect(),
        None => String::new(),
    }
}

pub fn owner_of(ip: IpAddr) -> Option<&'static str> {
    network_of(ip).map(|n| n.name.as_str())
}

pub fn country_name(code: &str) -> Option<&'static str> {
    static NAMES: OnceLock<std::collections::HashMap<String, String>> = OnceLock::new();
    NAMES
        .get_or_init(|| serde_json::from_str(include_str!("../data/countries.json")).expect("countries.json"))
        .get(code)
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(ip: &str) -> Option<&'static str> {
        owner_of(ip.parse().unwrap())
    }

    #[test]
    fn names_well_known_addresses() {
        assert_eq!(owner("1.1.1.1"), Some("Cloudflare"));
        assert_eq!(owner("8.8.8.8"), Some("Google"));
        assert_eq!(owner("17.253.144.10"), Some("Apple"));
        assert_eq!(owner("160.79.104.10"), Some("Anthropic"));
        assert_eq!(owner("140.82.112.3"), Some("GitHub"));
        assert_eq!(owner("149.154.167.50"), Some("Telegram"));
        assert_eq!(owner("157.240.1.35"), Some("Meta"));
        assert_eq!(owner("2606:4700:4700::1111"), Some("Cloudflare"));
        assert_eq!(owner("::ffff:1.1.1.1"), Some("Cloudflare"));
        let n = network_of("160.79.104.10".parse().unwrap()).unwrap();
        assert_eq!((n.number, n.country), (399358, Some("United States")));
        assert_eq!(flag("India"), "🇮🇳");
        assert_eq!(flag("Nowhere"), "");
        assert!(block_country("153.52.255.89".parse().unwrap()).is_some());
        assert_eq!(block_country("10.0.0.1".parse().unwrap()), None);
    }

    #[test]
    fn private_and_unrouted_addresses_have_no_owner() {
        for ip in ["10.0.0.1", "192.168.1.1", "127.0.0.1", "0.0.0.0", "255.255.255.255", "fe80::1", "::1"] {
            assert_eq!(owner(ip), None, "{ip}");
        }
    }

    #[test]
    fn lookups_respect_the_edges_of_a_range() {
        let r = Ranges { starts: vec![10u32, 30], ends: vec![19, 39], owners: vec![1, 2] };
        assert_eq!([9, 10, 19, 20, 30, 39, 40].map(|ip| r.find(ip)), [None, Some(1), Some(1), None, Some(2), Some(2), None]);
    }
}
