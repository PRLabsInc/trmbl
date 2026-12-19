use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::net::IpAddr;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/cities.zst"));

const MAGIC_IN: &[u8; 8] = b"TRCITY02";
const MAGIC: &[u8; 8] = b"TRCITYF1";
const HEAD: u64 = 32;
const POINT: u64 = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub lat: f32,
    pub lon: f32,
    pub country: Option<&'static str>,
    pub city: String,
}

pub struct Table {
    file: File,
    points: u64,
    names: u64,
    v4: u64,
    v6: u64,
}

impl Table {
    pub fn open(path: &Path) -> Option<Table> {
        let file = File::open(path).ok()?;
        let mut head = [0u8; HEAD as usize];
        file.read_exact_at(&mut head, 0).ok()?;
        if &head[..8] != MAGIC {
            return None;
        }
        let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap_or_default()) as u64;
        let table = Table { file, points: word(8), names: word(12), v4: word(16), v6: word(20) };
        let want = HEAD + table.points * POINT + table.names + table.v4 * 8 + table.v6 * 12;
        (table.file.metadata().ok()?.len() == want).then_some(table)
    }

    fn names_at(&self) -> u64 {
        HEAD + self.points * POINT
    }

    fn v4_at(&self) -> u64 {
        self.names_at() + self.names
    }

    fn v6_at(&self) -> u64 {
        self.v4_at() + self.v4 * 8
    }

    fn row(&self, wide: bool, k: u64) -> Option<(u64, u32)> {
        if wide {
            let mut b = [0u8; 12];
            self.file.read_exact_at(&mut b, self.v6_at() + k * 12).ok()?;
            Some((u64::from_le_bytes(b[..8].try_into().ok()?), u32::from_le_bytes(b[8..].try_into().ok()?)))
        } else {
            let mut b = [0u8; 8];
            self.file.read_exact_at(&mut b, self.v4_at() + k * 8).ok()?;
            Some((u32::from_le_bytes(b[..4].try_into().ok()?) as u64, u32::from_le_bytes(b[4..].try_into().ok()?)))
        }
    }

    fn point(&self, i: u32) -> Option<Place> {
        let i = i.checked_sub(1)? as u64;
        if i >= self.points {
            return None;
        }
        let mut b = [0u8; POINT as usize];
        self.file.read_exact_at(&mut b, HEAD + i * POINT).ok()?;
        let la = i16::from_le_bytes([b[0], b[1]]);
        let lo = i16::from_le_bytes([b[2], b[3]]);
        let cc = std::str::from_utf8(&b[4..6]).ok()?.to_string();
        let off = u32::from_le_bytes(b[6..10].try_into().ok()?) as u64;
        let len = u16::from_le_bytes([b[10], b[11]]) as usize;
        let mut name = vec![0u8; len];
        self.file.read_exact_at(&mut name, self.names_at() + off).ok()?;
        Some(Place { lat: la as f32 / 10.0, lon: lo as f32 / 10.0, country: crate::owners::country_name(&cc), city: String::from_utf8_lossy(&name).into_owned() })
    }

    pub fn find(&self, ip: IpAddr) -> Option<Place> {
        let (wide, key, rows) = match ip.to_canonical() {
            IpAddr::V4(a) => (false, u32::from(a) as u64, self.v4),
            IpAddr::V6(a) => (true, (u128::from(a) >> 64) as u64, self.v6),
        };
        let (mut lo, mut hi) = (0u64, rows);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.row(wide, mid)?.0 <= key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let (_, i) = self.row(wide, lo.checked_sub(1)?)?;
        self.point(i)
    }
}

fn varint(r: &mut impl Read) -> std::io::Result<u64> {
    let (mut n, mut shift) = (0u64, 0u32);
    loop {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        n |= ((b[0] & 0x7F) as u64) << shift;
        if b[0] & 0x80 == 0 {
            return Ok(n);
        }
        shift += 7;
        if shift > 63 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
}

fn unzig(n: u64) -> i16 {
    ((n >> 1) as i64 ^ -((n & 1) as i64)) as i16
}

pub fn unpack(input: impl Read, out: &Path) -> std::io::Result<()> {
    let mut r = BufReader::with_capacity(1 << 16, input);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC_IN {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let count = varint(&mut r)?;
    let mut points = Vec::with_capacity(count as usize * POINT as usize);
    let mut names = Vec::new();
    for _ in 0..count {
        let la = unzig(varint(&mut r)?);
        let lo = unzig(varint(&mut r)?);
        let mut cc = [0u8; 2];
        r.read_exact(&mut cc)?;
        let len = varint(&mut r)? as usize;
        let mut name = vec![0u8; len];
        r.read_exact(&mut name)?;
        points.extend_from_slice(&la.to_le_bytes());
        points.extend_from_slice(&lo.to_le_bytes());
        points.extend_from_slice(&cc);
        points.extend_from_slice(&(names.len() as u32).to_le_bytes());
        points.extend_from_slice(&(len as u16).to_le_bytes());
        names.extend_from_slice(&name);
    }
    let tmp = out.with_extension("part");
    let file = File::create(&tmp)?;
    let mut w = BufWriter::with_capacity(1 << 20, &file);
    w.write_all(&[0u8; HEAD as usize])?;
    w.write_all(&points)?;
    w.write_all(&names)?;
    let mut counts = [0u64; 2];
    for (k, wide) in [false, true].into_iter().enumerate() {
        let rows = varint(&mut r)?;
        let mut start = 0u64;
        for _ in 0..rows {
            start = start.wrapping_add(varint(&mut r)?);
            let i = varint(&mut r)? as u32;
            if wide {
                w.write_all(&start.to_le_bytes())?;
            } else {
                w.write_all(&(start as u32).to_le_bytes())?;
            }
            w.write_all(&i.to_le_bytes())?;
        }
        counts[k] = rows;
    }
    w.flush()?;
    drop(w);
    let mut head = [0u8; HEAD as usize];
    head[..8].copy_from_slice(MAGIC);
    for (k, v) in [count, names.len() as u64, counts[0], counts[1]].into_iter().enumerate() {
        head[8 + k * 4..12 + k * 4].copy_from_slice(&(v as u32).to_le_bytes());
    }
    file.write_all_at(&head, 0)?;
    file.sync_all()?;
    std::fs::rename(&tmp, out)
}

fn stamp(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn home() -> PathBuf {
    crate::store::data_dir().join(format!("cities-{:016x}.bin", stamp(PACKED)))
}

fn table() -> &'static Option<Table> {
    static TABLE: OnceLock<Option<Table>> = OnceLock::new();
    TABLE.get_or_init(|| {
        if PACKED.is_empty() {
            return None;
        }
        let path = home();
        if let Some(t) = Table::open(&path) {
            return Some(t);
        }
        let dir = path.parent()?.to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(list) = std::fs::read_dir(&dir) {
            for e in list.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("cities-") && e.path() != path {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        unpack(zstd::stream::read::Decoder::new(PACKED).ok()?, &path).ok()?;
        Table::open(&path)
    })
}

static READY: OnceLock<()> = OnceLock::new();

pub fn warm() {
    if PACKED.is_empty() || READY.get().is_some() {
        return;
    }
    std::thread::Builder::new()
        .name("cities".into())
        .spawn(|| {
            table();
            let _ = READY.set(());
        })
        .ok();
}

pub fn find(ip: IpAddr) -> Option<Place> {
    static SEEN: OnceLock<Mutex<HashMap<IpAddr, Option<Place>>>> = OnceLock::new();
    READY.get()?;
    let seen = SEEN.get_or_init(Default::default);
    if let Some(p) = seen.lock().ok()?.get(&ip) {
        return p.clone();
    }
    let found = table().as_ref()?.find(ip);
    seen.lock().ok()?.insert(ip, found.clone());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(n: u64, out: &mut Vec<u8>) {
        let mut n = n;
        while n >= 0x80 {
            out.push((n & 0x7F) as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn zig(n: i64) -> u64 {
        ((n << 1) ^ (n >> 63)) as u64
    }

    #[test]
    fn a_packed_table_unpacks_and_finds_the_city_for_an_address() {
        let mut b = MAGIC_IN.to_vec();
        put(2, &mut b);
        for (la, lo, cc, name) in [(377i64, -1224i64, "US", "Springfield"), (-339, 1512, "AU", "Harbour Town")] {
            put(zig(la), &mut b);
            put(zig(lo), &mut b);
            b.extend_from_slice(cc.as_bytes());
            put(name.len() as u64, &mut b);
            b.extend_from_slice(name.as_bytes());
        }
        let v4 = [(0x01000000u64, 0u64), (0x0A000000, 1), (0x0B000000, 0), (0xC0000000, 2), (0xC1000000, 0)];
        put(v4.len() as u64, &mut b);
        let mut prev = 0;
        for (s, i) in v4 {
            put(s - prev, &mut b);
            put(i, &mut b);
            prev = s;
        }
        put(2, &mut b);
        put(0x2001_0db8_0000_0000, &mut b);
        put(2, &mut b);
        put(1, &mut b);
        put(0, &mut b);
        let dir = std::env::temp_dir().join(format!("trmbl-cities-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.bin");
        unpack(&b[..], &path).unwrap();
        let t = Table::open(&path).unwrap();
        let at = |s: &str| t.find(s.parse().unwrap()).map(|p| (p.city, p.lat, p.lon));
        assert_eq!(at("10.1.2.3"), Some(("Springfield".into(), 37.7, -122.4)));
        assert_eq!(at("192.0.2.1"), Some(("Harbour Town".into(), -33.9, 151.2)));
        assert_eq!(at("::ffff:10.0.0.1"), Some(("Springfield".into(), 37.7, -122.4)));
        assert_eq!(at("2001:db8::1").map(|x| x.0), Some("Harbour Town".into()));
        assert_eq!(at("2001:db8:0:1::1"), None);
        assert_eq!((at("0.0.0.1"), at("11.0.0.1"), at("200.0.0.1")), (None, None, None));
        assert_eq!(t.find("10.0.0.1".parse().unwrap()).unwrap().country, crate::owners::country_name("US"));
        assert!(unpack(&b"NOTCITY0"[..], &dir.join("bad.bin")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore]
    fn the_shipped_table_places_well_known_addresses() {
        let dir = std::env::temp_dir().join(format!("trmbl-cities-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("real.bin");
        let began = std::time::Instant::now();
        unpack(zstd::stream::read::Decoder::new(PACKED).unwrap(), &path).unwrap();
        let t = Table::open(&path).unwrap();
        let took = began.elapsed();
        let size = std::fs::metadata(&path).unwrap().len();
        for ip in ["8.8.8.8", "1.1.1.1", "2a00:1450:4001:80b::200e", "151.101.1.69", "203.0.113.9"] {
            eprintln!("{ip} -> {:?}", t.find(ip.parse().unwrap()));
        }
        eprintln!("unpacked {size} bytes in {took:?}");
        assert_eq!(t.find("8.8.8.8".parse().unwrap()).unwrap().country, crate::owners::country_name("US"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
