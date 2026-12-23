use crate::apps::{AppClass, AppInfo, Signer};
use crate::kinds::{Basis, Kind, Wire};
use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const SERVICE: &str = "trmbl";
const ACCOUNT: &str = "Local database key";
const EARLIER: &str = "earlier";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched<T> {
    pub key: String,
    pub value: T,
    pub first: i64,
    pub last: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bucket {
    pub hour: i64,
    pub app: String,
    pub process: String,
    pub company: String,
    pub host: String,
    pub likely: String,
    pub address: String,
    pub port: u16,
    pub udp: bool,
    pub kind: Kind,
    pub basis: Basis,
    pub wire: Wire,
    pub lan: bool,
}

impl Bucket {
    pub fn server(&self) -> &str {
        server_name(&self.host, &self.likely, &self.address)
    }
}

pub fn server_name<'a>(host: &'a str, likely: &'a str, address: &'a str) -> &'a str {
    match (host.is_empty(), likely.is_empty(), address.is_empty()) {
        (false, _, _) => host,
        (_, false, _) => likely,
        (_, _, false) => address,
        _ => "Many addresses at once",
    }
}

#[derive(Debug, Clone)]
pub struct Send {
    pub at: i64,
    pub app: String,
    pub process: String,
    pub company: String,
    pub host: String,
    pub likely: String,
    pub address: String,
    pub port: u16,
    pub udp: bool,
    pub kind: Kind,
    pub basis: Basis,
    pub wire: Wire,
    pub sent: i64,
    pub received: i64,
}

impl Send {
    pub fn server(&self) -> &str {
        server_name(&self.host, &self.likely, &self.address)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Amount {
    pub sent: i64,
    pub received: i64,
    pub connections: i64,
}

impl std::ops::AddAssign for Amount {
    fn add_assign(&mut self, o: Self) {
        self.sent += o.sent;
        self.received += o.received;
        self.connections += o.connections;
    }
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub at: i64,
    pub app: String,
    pub host: String,
    pub company: String,
    pub what: String,
    pub place: String,
    pub yours: bool,
    pub encrypted: bool,
    pub times: i64,
}

pub struct Store {
    db: Connection,
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TRMBL_DATA_DIR") {
        return PathBuf::from(dir);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("trmbl")
}

pub fn prepare_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir.join("icons"))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn database_key(dir: &Path) -> Result<String> {
    if std::env::var_os("TRMBL_DATA_DIR").is_some() {
        let file = dir.join("test.key");
        if let Ok(key) = std::fs::read_to_string(&file) {
            return Ok(key);
        }
        let key = fresh_key();
        std::fs::write(&file, &key)?;
        return Ok(key);
    }
    if crate::vault::exists(dir) {
        return crate::vault::open(dir).ok_or_else(|| anyhow!("This Mac's security chip did not unlock trmbl's history. It may have been copied from another Mac."));
    }
    if crate::vault::ready() {
        let key = fresh_key();
        set_aside(dir)?;
        crate::vault::keep(dir, &key)?;
        return Ok(key);
    }
    keychain_key()
}

fn set_aside(dir: &Path) -> std::io::Result<()> {
    if !dir.join("trmbl.db").exists() {
        return Ok(());
    }
    let earlier = dir.join(EARLIER);
    std::fs::create_dir_all(&earlier)?;
    for end in ["", "-wal", "-shm"] {
        let old = dir.join(format!("trmbl.db{end}"));
        if old.exists() {
            std::fs::rename(old, earlier.join(format!("trmbl.db{end}")))?;
        }
    }
    Ok(())
}

fn keychain_key() -> Result<String> {
    for service in [SERVICE] {
        match security_framework::passwords::get_generic_password(service, ACCOUNT) {
            Ok(bytes) => return Ok(String::from_utf8(bytes)?),
            Err(e) if e.code() == -25300 => {}
            Err(e) => return Err(anyhow!("The Keychain did not release trmbl's key: {e}")),
        }
    }
    if crate::vault::ready() {
        return Err(anyhow!("The Keychain no longer holds the key to your earlier history."));
    }
    let key = fresh_key();
    security_framework::passwords::set_generic_password(SERVICE, ACCOUNT, key.as_bytes())?;
    Ok(key)
}

fn fresh_key() -> String {
    let bytes: [u8; 32] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        prepare_dir(dir)?;
        let key = database_key(dir)?;
        Self::open_at(&dir.join("trmbl.db"), &key)
    }

    pub fn has_earlier(dir: &Path) -> bool {
        dir.join(EARLIER).join("trmbl.db").exists()
    }

    pub fn drop_earlier(dir: &Path) -> Result<()> {
        std::fs::remove_dir_all(dir.join(EARLIER))?;
        Ok(())
    }

    pub fn earlier_key() -> Result<String> {
        keychain_key()
    }

    pub fn merge(&mut self, dir: &Path, key: &str) -> Result<()> {
        let old = dir.join(EARLIER).join("trmbl.db");
        drop(Self::open_at(&old, key)?);
        self.db.execute("ATTACH DATABASE ?1 AS earlier KEY ?2", params![old.to_string_lossy(), format!("x'{key}'")])?;
        let done = self.db.execute_batch(
            "BEGIN;
             INSERT OR IGNORE INTO main.apps SELECT * FROM earlier.apps;
             INSERT INTO main.traffic SELECT * FROM earlier.traffic WHERE true
                ON CONFLICT DO UPDATE SET sent = sent + excluded.sent, received = received + excluded.received, connections = connections + excluded.connections;
             INSERT INTO main.sends (at, app, process, company, host, likely, address, port, udp, kind, basis, wire, sent, received)
                SELECT at, app, process, company, host, likely, address, port, udp, kind, basis, wire, sent, received FROM earlier.sends;
             INSERT INTO main.servers SELECT * FROM earlier.servers WHERE true ON CONFLICT DO UPDATE SET first = min(first, excluded.first);
             INSERT OR IGNORE INTO main.okay SELECT * FROM earlier.okay;
             INSERT INTO main.pulse SELECT * FROM earlier.pulse WHERE true ON CONFLICT DO UPDATE SET sent = sent + excluded.sent;
             INSERT OR IGNORE INTO main.findings SELECT * FROM earlier.findings;
             INSERT OR IGNORE INTO main.notes SELECT * FROM earlier.notes;
             INSERT INTO main.agent_counts SELECT * FROM earlier.agent_counts WHERE true ON CONFLICT DO UPDATE SET times = times + excluded.times;
             INSERT OR IGNORE INTO main.spans SELECT * FROM earlier.spans;
             INSERT OR IGNORE INTO main.installs (tool, verb, started, ended, agent, pid) SELECT tool, verb, started, ended, agent, pid FROM earlier.installs;
             INSERT OR IGNORE INTO main.install_sends
                SELECT m.id, s.server, s.company, s.sent, s.received, s.connections FROM earlier.install_sends s
                JOIN earlier.installs e ON e.id = s.install JOIN main.installs m ON m.started = e.started AND m.pid = e.pid;
             COMMIT;",
        );
        if done.is_err() {
            let _ = self.db.execute_batch("ROLLBACK");
        }
        self.db.execute_batch("DETACH DATABASE earlier")?;
        done?;
        Self::drop_earlier(dir)
    }

    pub fn open_at(path: &Path, key: &str) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "key", format!("x'{key}'"))?;
        db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .context("The local database could not be unlocked")?;
        db.pragma_update(None, "journal_mode", "wal")?;
        db.pragma_update(None, "secure_delete", "on")?;
        let old: bool = db.query_row(
            "SELECT count(*) > 0 FROM sqlite_master WHERE name = 'traffic'",
            [],
            |r| r.get(0),
        )? && db.query_row("SELECT count(*) = 0 FROM pragma_table_info('traffic') WHERE name = 'process'", [], |r| r.get(0))?;
        if old {
            db.execute_batch("ALTER TABLE traffic RENAME TO traffic_old; ALTER TABLE apps ADD COLUMN signer TEXT NOT NULL DEFAULT '';")?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS apps (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, class TEXT NOT NULL, path TEXT NOT NULL, bundle_id TEXT, via TEXT, signer TEXT NOT NULL, agent TEXT);
             CREATE TABLE IF NOT EXISTS agent_counts (
                hour INTEGER NOT NULL, agent TEXT NOT NULL, access TEXT NOT NULL, what TEXT NOT NULL, times INTEGER NOT NULL,
                PRIMARY KEY (hour, agent, access, what)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS spans (start INTEGER PRIMARY KEY, last INTEGER NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS installs (
                id INTEGER PRIMARY KEY, tool TEXT NOT NULL, verb TEXT NOT NULL, started INTEGER NOT NULL, ended INTEGER NOT NULL,
                agent TEXT, pid INTEGER NOT NULL, UNIQUE (started, pid));
             CREATE TABLE IF NOT EXISTS install_sends (
                install INTEGER NOT NULL, server TEXT NOT NULL, company TEXT NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL,
                connections INTEGER NOT NULL, PRIMARY KEY (install, server, company)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS traffic (
                hour INTEGER NOT NULL, app TEXT NOT NULL, process TEXT NOT NULL, company TEXT NOT NULL, host TEXT NOT NULL,
                likely TEXT NOT NULL, address TEXT NOT NULL, port INTEGER NOT NULL, udp INTEGER NOT NULL, kind TEXT NOT NULL,
                basis TEXT NOT NULL, wire TEXT NOT NULL, lan INTEGER NOT NULL,
                sent INTEGER NOT NULL, received INTEGER NOT NULL, connections INTEGER NOT NULL,
                PRIMARY KEY (hour, app, process, company, host, likely, address, port, udp, kind, basis, wire, lan)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS sends (
                id INTEGER PRIMARY KEY, at INTEGER NOT NULL, app TEXT NOT NULL, process TEXT NOT NULL, company TEXT NOT NULL,
                host TEXT NOT NULL, likely TEXT NOT NULL, address TEXT NOT NULL, port INTEGER NOT NULL, udp INTEGER NOT NULL,
                kind TEXT NOT NULL, basis TEXT NOT NULL, wire TEXT NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS sends_at ON sends (at);
             CREATE TABLE IF NOT EXISTS servers (server TEXT PRIMARY KEY, first INTEGER NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS blocked (
                server TEXT NOT NULL, company TEXT NOT NULL, address TEXT NOT NULL, last INTEGER NOT NULL, list TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (server, address)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS okay (server TEXT PRIMARY KEY) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS pulse (
                minute INTEGER NOT NULL, app TEXT NOT NULL, sent INTEGER NOT NULL, PRIMARY KEY (minute, app)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS findings (
                app TEXT NOT NULL, host TEXT NOT NULL, what TEXT NOT NULL, place TEXT NOT NULL, encrypted INTEGER NOT NULL,
                company TEXT NOT NULL, yours INTEGER NOT NULL,
                at INTEGER NOT NULL, times INTEGER NOT NULL,
                PRIMARY KEY (app, host, what, place, encrypted)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS notes (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS removals (
                id INTEGER PRIMARY KEY, broker TEXT NOT NULL, kind TEXT NOT NULL, url TEXT NOT NULL, status TEXT NOT NULL,
                sent_at INTEGER, follow_up_at INTEGER, updated_at INTEGER NOT NULL, UNIQUE (broker, kind, url));
             CREATE TABLE IF NOT EXISTS removal_events (
                id INTEGER PRIMARY KEY, removal INTEGER NOT NULL REFERENCES removals (id) ON DELETE CASCADE,
                at INTEGER NOT NULL, note TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS breaches (
                id INTEGER PRIMARY KEY, name TEXT NOT NULL, site TEXT NOT NULL, date TEXT NOT NULL, stealer INTEGER NOT NULL,
                classes TEXT NOT NULL, done TEXT NOT NULL, added_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS notices (
                key TEXT PRIMARY KEY, area TEXT NOT NULL, level TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL,
                todo TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL, okay INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS watched (
                kind TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
                PRIMARY KEY (kind, key)) WITHOUT ROWID;",
        )?;
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('apps') WHERE name = 'agent'", [], |r| r.get(0))? {
            db.execute_batch("ALTER TABLE apps ADD COLUMN agent TEXT;")?;
        }
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('blocked') WHERE name = 'list'", [], |r| r.get(0))? {
            db.execute_batch("ALTER TABLE blocked ADD COLUMN list TEXT NOT NULL DEFAULT '';")?;
        }
        if old {
            db.execute_batch(
                "INSERT OR IGNORE INTO traffic SELECT hour, app, '', company, host, '', address, port, 0, kind, basis, 'unseen', lan,
                 sent, received, connections FROM traffic_old;
                 DROP TABLE traffic_old;
                 DELETE FROM notes WHERE key = 'profile';
                 VACUUM;",
            )?;
        }
        Ok(Self { db })
    }

    pub fn save_app(&self, app: &AppInfo) -> Result<()> {
        self.db.execute(
            "INSERT INTO apps (id, name, class, path, bundle_id, via, signer, agent) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (id) DO UPDATE SET name = ?2, class = ?3, path = ?4, bundle_id = ?5, via = coalesce(?6, via), signer = ?7, agent = coalesce(?8, agent)",
            params![app.id, app.name, app.class.id(), app.path, app.bundle_id, app.via, app.signer.text(), app.agent],
        )?;
        Ok(())
    }

    pub fn apps(&self) -> Result<HashMap<String, AppInfo>> {
        let mut q = self.db.prepare("SELECT id, name, class, path, bundle_id, via, signer, agent FROM apps")?;
        let rows = q.query_map([], |r| {
            Ok(AppInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                class: AppClass::from_id(&r.get::<_, String>(2)?),
                path: r.get(3)?,
                bundle_id: r.get(4)?,
                via: r.get(5)?,
                signer: Signer::from_text(&r.get::<_, String>(6)?),
                agent: r.get(7)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).map(|a| (a.id.clone(), a)).collect())
    }

    pub fn add_traffic(&mut self, rows: &HashMap<Bucket, Amount>, pulses: &HashMap<(i64, String), i64>, sends: &[Send]) -> Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut q = tx.prepare_cached(
                "INSERT INTO traffic VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT DO UPDATE SET sent = sent + ?14, received = received + ?15, connections = connections + ?16",
            )?;
            for (b, a) in rows {
                q.execute(params![
                    b.hour, b.app, b.process, b.company, b.host, b.likely, b.address, b.port, b.udp, b.kind.id(), b.basis.id(),
                    b.wire.id(), b.lan, a.sent, a.received, a.connections
                ])?;
            }
            let mut q = tx.prepare_cached("INSERT INTO pulse VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET sent = sent + ?3")?;
            for ((minute, app), sent) in pulses {
                q.execute(params![minute, app, sent])?;
            }
            let mut q = tx.prepare_cached(
                "INSERT INTO sends (at, app, process, company, host, likely, address, port, udp, kind, basis, wire, sent, received)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;
            let mut first = tx.prepare_cached("INSERT OR IGNORE INTO servers VALUES (?1, ?2)")?;
            for s in sends {
                q.execute(params![
                    s.at, s.app, s.process, s.company, s.host, s.likely, s.address, s.port, s.udp, s.kind.id(), s.basis.id(),
                    s.wire.id(), s.sent, s.received
                ])?;
                first.execute(params![s.server(), s.at])?;
            }
            tx.execute("DELETE FROM traffic WHERE sent <= 0 AND received <= 0 AND connections <= 0", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn traffic_since(&self, hour: i64) -> Result<Vec<(Bucket, Amount)>> {
        self.traffic_in(hour, i64::MAX)
    }

    pub fn traffic_in(&self, hour: i64, until: i64) -> Result<Vec<(Bucket, Amount)>> {
        let mut q = self.db.prepare(
            "SELECT app, process, company, host, likely, address, port, udp, kind, basis, wire, lan, sum(sent), sum(received),
             sum(connections), max(hour) FROM traffic WHERE hour >= ?1 AND hour < ?2
             GROUP BY app, process, company, host, likely, address, port, udp, kind, basis, wire, lan",
        )?;
        let rows = q.query_map([hour, until], |r| {
            let kind: String = r.get(8)?;
            let basis: String = r.get(9)?;
            let wire: String = r.get(10)?;
            Ok((
                Bucket {
                    hour: r.get(15)?,
                    app: r.get(0)?,
                    process: r.get(1)?,
                    company: r.get(2)?,
                    host: r.get(3)?,
                    likely: r.get(4)?,
                    address: r.get(5)?,
                    port: r.get(6)?,
                    udp: r.get(7)?,
                    kind: Kind::from_id(&kind).unwrap_or(Kind::Encrypted),
                    basis: Basis::from_id(&basis),
                    wire: Wire::from_id(&wire),
                    lan: r.get(11)?,
                },
                Amount { sent: r.get(12)?, received: r.get(13)?, connections: r.get(14)? },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn sends_since(&self, at: i64, most: usize) -> Result<Vec<Send>> {
        self.sends_in(at, i64::MAX, most)
    }

    pub fn sends_in(&self, at: i64, until: i64, most: usize) -> Result<Vec<Send>> {
        let mut q = self.db.prepare(
            "SELECT at, app, process, company, host, likely, address, port, udp, kind, basis, wire, sent, received
             FROM sends WHERE at >= ?1 AND at < ?3 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = q.query_map(params![at, most as i64, until], |r| {
            let kind: String = r.get(9)?;
            let basis: String = r.get(10)?;
            let wire: String = r.get(11)?;
            Ok(Send {
                at: r.get(0)?,
                app: r.get(1)?,
                process: r.get(2)?,
                company: r.get(3)?,
                host: r.get(4)?,
                likely: r.get(5)?,
                address: r.get(6)?,
                port: r.get(7)?,
                udp: r.get(8)?,
                kind: Kind::from_id(&kind).unwrap_or(Kind::Encrypted),
                basis: Basis::from_id(&basis),
                wire: Wire::from_id(&wire),
                sent: r.get(12)?,
                received: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn first_seen(&self) -> Result<HashMap<String, i64>> {
        let mut q = self.db.prepare("SELECT server, first FROM servers")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn okayed(&self) -> Result<std::collections::HashSet<String>> {
        let mut q = self.db.prepare("SELECT server FROM okay")?;
        let rows = q.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_okay(&self, server: &str, okay: bool) -> Result<()> {
        let sql = if okay { "INSERT OR IGNORE INTO okay VALUES (?1)" } else { "DELETE FROM okay WHERE server = ?1" };
        self.db.execute(sql, [server])?;
        Ok(())
    }

    pub fn apps_online(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.db.prepare("SELECT app, min(hour) FROM traffic WHERE lan = 0 AND app != '' GROUP BY app")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn used_since(&self, hour: i64) -> Result<(i64, i64)> {
        let vpn = crate::kinds::Kind::Vpn.id();
        Ok(self.db.query_row(
            "SELECT coalesce(sum(sent), 0), coalesce(sum(received), 0) FROM traffic WHERE hour >= ?1 AND lan = 0 AND kind != ?2",
            params![hour, vpn],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn used_by_day(&self, hour: i64) -> Result<Vec<(i64, i64, i64)>> {
        let vpn = crate::kinds::Kind::Vpn.id();
        let mut q = self.db.prepare("SELECT hour, sum(sent), sum(received) FROM traffic WHERE hour >= ?1 AND lan = 0 AND kind != ?2 GROUP BY hour ORDER BY hour")?;
        let rows = q.query_map(params![hour, vpn], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pulses_since(&self, minute: i64) -> Result<Vec<(i64, String, i64)>> {
        let mut q = self.db.prepare("SELECT minute, app, sent FROM pulse WHERE minute >= ?1 ORDER BY minute")?;
        let rows = q.query_map([minute], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_finding(&self, f: &Finding) -> Result<()> {
        self.db.execute(
            "INSERT INTO findings (app, host, what, place, encrypted, company, yours, at, times)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT DO UPDATE SET at = ?8, times = times + ?9, yours = max(yours, ?7)",
            params![f.app, f.host, f.what, f.place, f.encrypted, f.company, f.yours, f.at, f.times],
        )?;
        Ok(())
    }

    pub fn findings(&self) -> Result<Vec<Finding>> {
        let mut q = self.db.prepare(
            "SELECT at, app, host, company, what, place, yours, encrypted, times FROM findings
             ORDER BY at DESC LIMIT 2000",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Finding {
                at: r.get(0)?,
                app: r.get(1)?,
                host: r.get(2)?,
                company: r.get(3)?,
                what: r.get(4)?,
                place: r.get(5)?,
                yours: r.get(6)?,
                encrypted: r.get(7)?,
                times: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn sent_everywhere(&self) -> Result<Vec<crate::blocks::Sent>> {
        let mut q = self.db.prepare("SELECT host, likely, address, company, kind, max(hour), basis FROM traffic WHERE lan = 0 AND address != '' GROUP BY host, likely, address, company, kind, basis")?;
        let rows = q.query_map([], |r| {
            let (host, likely, address): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let server = server_name(&host, &likely, &address).to_string();
            Ok(crate::blocks::Sent { server, company: r.get(3)?, address, kind: r.get(4)?, basis: r.get(6)?, named: !host.is_empty(), last: r.get::<_, i64>(5)? * 3600 })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_cover(&self) -> Result<crate::blocks::Cover> {
        Ok(crate::blocks::cover(&self.sent_everywhere()?))
    }

    pub fn remember_blocked(&self) -> Result<()> {
        use crate::blocks::Block;
        let wanted = self.note::<crate::blocks::Blocks>("blocks").unwrap_or_default().chosen();
        let covered = |server: &str, company: &str| wanted.iter().any(|b| b.covers(server, company, None));
        let lists = wanted.iter().any(|b| matches!(b, Block::List(_)));
        let sent = if wanted.is_empty() { vec![] } else { self.sent_everywhere()? };
        let cover = if lists { crate::blocks::cover(&sent) } else { Default::default() };
        let tx = self.db.unchecked_transaction()?;
        for (list, address) in &cover.shared {
            tx.execute("UPDATE blocked SET list = '' WHERE address = ?1 AND list = ?2", [address, list])?;
        }
        for (server, company, address, list) in self.blocked_rows()? {
            let listed = !list.is_empty() && wanted.contains(&Block::List(list));
            if !listed && !covered(&server, &company) {
                tx.execute("DELETE FROM blocked WHERE server = ?1 AND address = ?2", [server, address])?;
            }
        }
        for block in &wanted {
            if let Block::Server(name) = block {
                if name.parse::<std::net::IpAddr>().is_ok() {
                    Self::keep_address(&tx, name, "", name, 0)?;
                }
            }
        }
        for s in &sent {
            if covered(&s.server, &s.company) {
                Self::keep_address(&tx, &s.server, &s.company, &s.address, s.last)?;
            }
        }
        for (list, s) in cover.keep.iter().filter(|(l, _)| wanted.contains(&Block::List(l.clone()))) {
            Self::keep_address(&tx, &s.server, &s.company, &s.address, s.last)?;
            tx.execute("UPDATE blocked SET list = ?1 WHERE server = ?2 AND address = ?3", params![list, s.server, s.address])?;
        }
        tx.execute("DELETE FROM blocked WHERE last < (SELECT max(o.last) FROM blocked o WHERE o.server = blocked.server) - ?1", [30 * 86400])?;
        tx.commit()?;
        Ok(())
    }

    fn keep_address(db: &Connection, server: &str, company: &str, address: &str, at: i64) -> rusqlite::Result<usize> {
        db.execute(
            "INSERT INTO blocked (server, company, address, last) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET company = CASE WHEN ?2 = '' THEN company ELSE ?2 END, last = max(last, ?4)",
            params![server, company, address, at],
        )
    }

    fn blocked_rows(&self) -> Result<Vec<(String, String, String, String)>> {
        let mut q = self.db.prepare("SELECT server, company, address, list FROM blocked")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn blocked_addresses(&self) -> Result<Vec<crate::blocks::Seen>> {
        Ok(self.blocked_rows()?.into_iter().map(|(server, company, address, list)| crate::blocks::Seen { server, company, address, list }).collect())
    }

    pub fn looked_up(&self, server: &str, addresses: &[String], at: i64) -> Result<()> {
        let company: String = self
            .db
            .query_row("SELECT company FROM blocked WHERE server = ?1 AND company != '' LIMIT 1", [server], |r| r.get(0))
            .optional()?
            .unwrap_or_default();
        for address in addresses {
            Self::keep_address(&self.db, server, &company, address, at)?;
        }
        Ok(())
    }

    pub fn note<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let text: Option<String> =
            self.db.query_row("SELECT value FROM notes WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten();
        serde_json::from_str(&text?).ok()
    }

    pub fn set_note<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO notes VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn save_notice(&self, n: &crate::notices::Notice) -> Result<()> {
        self.db.execute(
            "INSERT INTO notices (key, area, level, title, detail, todo, first, last) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (key) DO UPDATE SET area = ?2, level = ?3, title = ?4, detail = ?5, todo = ?6, first = min(first, ?7), last = max(last, ?8)",
            params![n.key, n.area.name(), crate::notices::level_name(n.level), n.title, n.detail, n.todo, n.first, n.last],
        )?;
        Ok(())
    }

    pub fn notices(&self) -> Result<Vec<crate::notices::Notice>> {
        let mut q = self.db.prepare("SELECT key, area, level, title, detail, todo, first, last, okay FROM notices ORDER BY last DESC")?;
        let rows = q.query_map([], |r| {
            Ok(crate::notices::Notice {
                key: r.get(0)?,
                area: crate::notices::Area::from_name(&r.get::<_, String>(1)?),
                level: crate::notices::level_from(&r.get::<_, String>(2)?),
                title: r.get(3)?,
                detail: r.get(4)?,
                todo: r.get(5)?,
                first: r.get(6)?,
                last: r.get(7)?,
                okay: r.get::<_, i64>(8)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn okay_notice(&self, key: &str, okay: bool) -> Result<()> {
        self.db.execute("UPDATE notices SET okay = ?2 WHERE key = ?1", params![key, okay as i64])?;
        Ok(())
    }

    pub fn watched<T: DeserializeOwned>(&self, kind: &str) -> Result<Vec<Watched<T>>> {
        let mut q = self.db.prepare("SELECT key, value, first, last FROM watched WHERE kind = ?1 ORDER BY first")?;
        let rows = q.query_map([kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))?;
        let mut out = vec![];
        for row in rows {
            let (key, value, first, last) = row?;
            if let Ok(value) = serde_json::from_str(&value) {
                out.push(Watched { key, value, first, last });
            }
        }
        Ok(out)
    }

    pub fn watch<T: Serialize>(&self, kind: &str, key: &str, value: &T, at: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO watched (kind, key, value, first, last) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT (kind, key) DO UPDATE SET value = ?3, last = max(last, ?4)",
            params![kind, key, serde_json::to_string(value)?, at],
        )?;
        Ok(())
    }

    pub fn unwatch(&self, kind: &str, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM watched WHERE kind = ?1 AND key = ?2", params![kind, key])?;
        Ok(())
    }

    pub fn add_agent_counts(&mut self, rows: &HashMap<(i64, crate::agents::Seen), i64>) -> Result<()> {
        let tx = self.db.transaction()?;
        for ((hour, seen), times) in rows {
            tx.execute(
                "INSERT INTO agent_counts (hour, agent, access, what, times) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT DO UPDATE SET times = times + excluded.times",
                params![hour, seen.agent, seen.access.id(), seen.what, times],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn agent_counts_in(&self, hour: i64, until: i64) -> Result<Vec<(i64, crate::agents::Seen, i64)>> {
        let mut q = self.db.prepare("SELECT hour, agent, access, what, times FROM agent_counts WHERE hour >= ?1 AND hour < ?2 ORDER BY hour, agent, access, what")?;
        let rows = q.query_map([hour, until], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(hour, agent, access, what, times)| Some((hour, crate::agents::Seen { agent, access: crate::agents::Access::from_id(&access)?, what }, times)))
            .collect())
    }

    pub fn connections_by_hour(&self, hour: i64, until: i64) -> Result<Vec<(i64, String, i64)>> {
        let mut q = self.db.prepare("SELECT hour, app, sum(connections) FROM traffic WHERE hour >= ?1 AND hour < ?2 AND lan = 0 GROUP BY hour, app ORDER BY hour, app")?;
        let rows = q.query_map([hour, until], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn beat(&self, start: i64, now: i64) -> Result<()> {
        self.db.execute("INSERT INTO spans (start, last) VALUES (?1, ?2) ON CONFLICT (start) DO UPDATE SET last = ?2", [start, now])?;
        Ok(())
    }

    pub fn start_install(&self, command: &crate::installs::Command, started: i64, pid: i32, agent: Option<&str>) -> Result<i64> {
        self.db.execute(
            "INSERT INTO installs (tool, verb, started, ended, agent, pid) VALUES (?1, ?2, ?3, 0, ?4, ?5) ON CONFLICT (started, pid) DO UPDATE SET ended = 0",
            params![command.tool, command.verb, started, agent, pid],
        )?;
        Ok(self.db.query_row("SELECT id FROM installs WHERE started = ?1 AND pid = ?2", params![started, pid], |r| r.get(0))?)
    }

    pub fn end_installs(&self, ids: &[i64], at: i64) -> Result<()> {
        for id in ids {
            self.db.execute("UPDATE installs SET ended = ?2 WHERE id = ?1 AND ended = 0", [*id, at])?;
        }
        Ok(())
    }

    pub fn lose_installs(&self, running: &[i64]) -> Result<()> {
        let mut q = self.db.prepare("SELECT id FROM installs WHERE ended = 0")?;
        let open: Vec<i64> = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for id in open.into_iter().filter(|id| !running.contains(id)) {
            self.db.execute("UPDATE installs SET ended = ?2 WHERE id = ?1", [id, crate::installs::LOST])?;
        }
        Ok(())
    }

    pub fn add_install_sends(&mut self, rows: &HashMap<(i64, String, String), Amount>) -> Result<()> {
        let tx = self.db.transaction()?;
        for ((install, server, company), a) in rows {
            tx.execute(
                "INSERT INTO install_sends (install, server, company, sent, received, connections) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT DO UPDATE SET sent = sent + ?4, received = received + ?5, connections = connections + ?6",
                params![install, server, company, a.sent, a.received, a.connections],
            )?;
        }
        tx.execute("DELETE FROM install_sends WHERE sent = 0 AND received = 0 AND connections = 0", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn installs_in(&self, since: i64, until: i64) -> Result<Vec<crate::installs::Install>> {
        let mut q = self.db.prepare("SELECT id, tool, verb, started, ended, agent FROM installs WHERE started >= ?1 AND started < ?2 ORDER BY started DESC, id DESC")?;
        let mut out: Vec<crate::installs::Install> = q
            .query_map([since, until], |r| Ok(crate::installs::Install { id: r.get(0)?, tool: r.get(1)?, verb: r.get(2)?, started: r.get(3)?, ended: r.get(4)?, agent: r.get(5)?, sends: vec![] }))?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self.db.prepare("SELECT server, company, sent, received, connections FROM install_sends WHERE install = ?1 ORDER BY sent + received DESC, server")?;
        for i in &mut out {
            i.sends = q
                .query_map([i.id], |r| Ok(crate::installs::Sent { server: r.get(0)?, company: r.get(1)?, amount: Amount { sent: r.get(2)?, received: r.get(3)?, connections: r.get(4)? } }))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(out)
    }

    pub fn spans(&self) -> Result<Vec<(i64, i64)>> {
        let mut q = self.db.prepare("SELECT start, last FROM spans ORDER BY start")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn prune(&self, oldest: i64) -> Result<()> {
        self.remember_blocked()?;
        self.db.execute("DELETE FROM notices WHERE last < ?1", [oldest])?;
        self.db.execute("DELETE FROM watched WHERE kind IN ('outage', 'away') AND last < ?1", [oldest])?;
        self.db.execute("DELETE FROM traffic WHERE hour < ?1", [oldest / 3600])?;
        self.db.execute("DELETE FROM pulse WHERE minute < ?1", [oldest.max(jiff::Timestamp::now().as_second() - 8 * 86400) / 60])?;
        self.db.execute("DELETE FROM findings WHERE at < ?1", [oldest])?;
        self.db.execute("DELETE FROM agent_counts WHERE hour < ?1", [oldest / 3600])?;
        self.db.execute("DELETE FROM spans WHERE last < ?1", [oldest])?;
        self.db.execute("DELETE FROM installs WHERE started < ?1", [oldest])?;
        self.db.execute("DELETE FROM install_sends WHERE install NOT IN (SELECT id FROM installs)", [])?;
        self.db.execute("DELETE FROM sends WHERE at < ?1", [oldest.max(jiff::Timestamp::now().as_second() - 7 * 86400)])?;
        self.db.execute("DELETE FROM sends WHERE id <= (SELECT max(id) - 400000 FROM sends)", [])?;
        Ok(())
    }

    pub fn erase_traffic(&self) -> Result<()> {
        self.remember_blocked()?;
        self.db.execute_batch("DELETE FROM traffic; DELETE FROM pulse; DELETE FROM findings; DELETE FROM agent_counts; DELETE FROM spans; DELETE FROM installs; DELETE FROM install_sends; DELETE FROM apps; DELETE FROM sends; DELETE FROM servers; DELETE FROM okay; DELETE FROM notices; DELETE FROM watched; DELETE FROM notes WHERE key IN ('startup_seen', 'remote_seen', 'online_seen'); VACUUM;")?;
        Ok(())
    }

    pub fn erase_everything(&self) -> Result<()> {
        self.erase_traffic()?;
        self.db.execute_batch("DELETE FROM blocked; DELETE FROM notes; DELETE FROM removal_events; DELETE FROM removals; DELETE FROM breaches; VACUUM;")?;
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp() -> Store {
        let path = std::env::temp_dir().join(format!("trmbl-test-{}.db", rand::random::<u64>()));
        Store::open_at(&path, &fresh_key()).unwrap()
    }

    #[test]
    fn the_file_on_disk_is_unreadable_without_the_key() {
        let path = std::env::temp_dir().join(format!("trmbl-test-{}.db", rand::random::<u64>()));
        let key = fresh_key();
        let store = Store::open_at(&path, &key).unwrap();
        store.set_note("profile", &"ana@sample.test").unwrap();
        drop(store);
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"));
        assert!(!raw.windows(15).any(|w| w == b"ana@sample.test"));
        assert!(Store::open_at(&path, &fresh_key()).is_err());
        assert_eq!(Store::open_at(&path, &key).unwrap().note::<String>("profile").unwrap(), "ana@sample.test");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    #[ignore]
    fn reads_a_large_history_quickly() {
        let mut s = temp();
        let mut rows = HashMap::new();
        for i in 0..300_000i64 {
            rows.insert(
                Bucket {
                    hour: i % 720,
                    app: format!("app{}", i % 60),
                    process: String::new(),
                    company: format!("c{}", i % 900),
                    host: String::new(),
                    likely: String::new(),
                    address: format!("10.{}.{}.{}", i % 7, i % 251, i % 241),
                    port: 443,
                    udp: false,
                    kind: Kind::Web,
                    basis: Basis::Name,
                    wire: Wire::Tls,
                    lan: false,
                },
                Amount { sent: 1, received: 1, connections: 1 },
            );
        }
        s.add_traffic(&rows, &HashMap::new(), &[]).unwrap();
        for since in [0, 600, 696, 719] {
            let at = std::time::Instant::now();
            let n = s.traffic_since(since).unwrap().len();
            println!("since {since}: {n} rows in {:?}", at.elapsed());
        }
    }

    #[test]
    fn history_from_the_first_version_is_kept_and_the_profile_is_removed() {
        let path = std::env::temp_dir().join(format!("trmbl-test-{}.db", rand::random::<u64>()));
        let key = fresh_key();
        {
            let db = Connection::open(&path).unwrap();
            db.pragma_update(None, "key", format!("x'{key}'")).unwrap();
            db.execute_batch(
                "CREATE TABLE apps (id TEXT PRIMARY KEY, name TEXT NOT NULL, class TEXT NOT NULL, path TEXT NOT NULL, bundle_id TEXT, via TEXT);
                 CREATE TABLE traffic (hour INTEGER NOT NULL, app TEXT NOT NULL, company TEXT NOT NULL, host TEXT NOT NULL, address TEXT NOT NULL,
                    port INTEGER NOT NULL, kind TEXT NOT NULL, basis TEXT NOT NULL, lan INTEGER NOT NULL, sent INTEGER NOT NULL,
                    received INTEGER NOT NULL, connections INTEGER NOT NULL,
                    PRIMARY KEY (hour, app, company, host, address, port, kind, basis, lan)) WITHOUT ROWID;
                 CREATE TABLE findings (app TEXT NOT NULL, host TEXT NOT NULL, what TEXT NOT NULL, place TEXT NOT NULL, encrypted INTEGER NOT NULL,
                    company TEXT NOT NULL, yours INTEGER NOT NULL, at INTEGER NOT NULL, times INTEGER NOT NULL,
                    PRIMARY KEY (app, host, what, place, encrypted)) WITHOUT ROWID;
                 CREATE TABLE notes (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO notes VALUES ('profile', '{}'), ('keep_days', '7');
                 INSERT INTO apps VALUES ('a', 'A', 'app', '/a', 'a', NULL);
                 INSERT INTO traffic VALUES (5, 'a', 'Google', '', '', 443, 'web', 'name', 0, 10, 20, 1);",
            )
            .unwrap();
        }
        let mut s = Store::open_at(&path, &key).unwrap();
        let rows = s.traffic_since(0).unwrap();
        assert_eq!((rows.len(), rows[0].0.company.as_str(), rows[0].1.sent), (1, "Google", 10));
        assert_eq!(s.note::<i64>("keep_days"), Some(7));
        assert!(s.note::<serde_json::Value>("profile").is_none());
        assert_eq!(s.apps().unwrap()["a"].signer, Signer::NotChecked);
        s.add_traffic(&HashMap::new(), &HashMap::new(), &[]).unwrap();
        drop(s);
        assert_eq!(Store::open_at(&path, &key).unwrap().traffic_since(0).unwrap().len(), 1);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn earlier_history_is_set_aside_and_comes_back_whole() {
        let dir = std::env::temp_dir().join(format!("trmbl-earlier-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old_key, new_key) = ("ab".repeat(32), "cd".repeat(32));
        {
            let old = Store::open_at(&dir.join("trmbl.db"), &old_key).unwrap();
            old.set_okay("a.sample.test", true).unwrap();
            old.db.execute_batch("INSERT INTO servers VALUES ('a.sample.test', 5); INSERT INTO pulse VALUES (1, 'x', 10);").unwrap();
        }
        assert!(!Store::has_earlier(&dir));
        set_aside(&dir).unwrap();
        assert!(Store::has_earlier(&dir) && !dir.join("trmbl.db").exists());
        let mut new = Store::open_at(&dir.join("trmbl.db"), &new_key).unwrap();
        new.db.execute_batch("INSERT INTO servers VALUES ('a.sample.test', 9); INSERT INTO pulse VALUES (1, 'x', 4);").unwrap();
        assert!(new.merge(&dir, &new_key).is_err());
        assert!(Store::has_earlier(&dir));
        new.merge(&dir, &old_key).unwrap();
        assert!(!Store::has_earlier(&dir));
        let first: i64 = new.db.query_row("SELECT first FROM servers", [], |r| r.get(0)).unwrap();
        let sent: i64 = new.db.query_row("SELECT sent FROM pulse", [], |r| r.get(0)).unwrap();
        assert_eq!((first, sent, new.okayed().unwrap().len()), (5, 14, 1));
        set_aside(&dir.join("nothing")).unwrap();
        drop(new);
        std::fs::remove_dir_all(dir).unwrap();
    }


    fn sent_to(server: &str, company: &str, address: &str, at: i64) -> HashMap<Bucket, Amount> {
        let bucket = Bucket {
            hour: at / 3600,
            app: "a".into(),
            process: String::new(),
            company: company.into(),
            host: server.into(),
            likely: String::new(),
            address: address.into(),
            port: 443,
            udp: false,
            kind: Kind::Web,
            basis: Basis::Name,
            wire: Wire::Tls,
            lan: false,
        };
        HashMap::from([(bucket, Amount { sent: 10, received: 10, connections: 1 })])
    }

    fn addresses(s: &Store) -> Vec<String> {
        s.blocked_addresses().unwrap().into_iter().map(|x| x.address).collect()
    }

    #[test]
    fn blocked_addresses_outlive_the_history_they_came_from() {
        use crate::blocks::{Block, Blocks};
        let day = 86_400;
        let mut s = temp();
        s.add_traffic(&sent_to("a.example", "Alpha", "203.0.113.5", 0), &HashMap::new(), &[]).unwrap();
        s.add_traffic(&sent_to("b.example", "Beta", "203.0.113.6", 0), &HashMap::new(), &[]).unwrap();
        s.add_traffic(&sent_to("c.example", "Gamma", "203.0.113.7", 0), &HashMap::new(), &[]).unwrap();
        let mut blocks = Blocks::default();
        blocks.toggle(Block::Server("a.example".into()));
        blocks.save_as("Work");
        blocks.switch(None);
        blocks.toggle(Block::Company("Beta".into()));
        blocks.toggle(Block::Server("198.51.100.4".into()));
        s.set_note("blocks", &blocks).unwrap();
        s.prune(31 * day).unwrap();
        assert!(s.traffic_since(0).unwrap().is_empty());
        assert_eq!(addresses(&s), ["198.51.100.4", "203.0.113.5", "203.0.113.6"]);
        s.erase_traffic().unwrap();
        assert_eq!(addresses(&s).len(), 3);
        s.set_note("blocks", &Blocks::default()).unwrap();
        s.remember_blocked().unwrap();
        assert!(addresses(&s).is_empty());
        s.set_note("blocks", &blocks).unwrap();
        s.remember_blocked().unwrap();
        s.erase_everything().unwrap();
        assert!(addresses(&s).is_empty());
    }

    #[test]
    fn a_list_blocks_what_it_alone_uses_and_lets_go_when_an_address_turns_shared() {
        use crate::blocks::{Block, Blocks};
        let mut s = temp();
        let tracked = |server: &str, address: &str, kind: Kind| {
            let mut m = sent_to(server, "Pixmoth", address, 0);
            let (mut bucket, amount) = m.drain().next().unwrap();
            bucket.kind = kind;
            HashMap::from([(bucket, amount)])
        };
        s.add_traffic(&tracked("ads.pixmoth.example", "203.0.113.20", Kind::Ads), &HashMap::new(), &[]).unwrap();
        s.add_traffic(&tracked("count.pixmoth.example", "203.0.113.21", Kind::Analytics), &HashMap::new(), &[]).unwrap();
        s.add_traffic(&tracked("shop.pixmoth.example", "203.0.113.22", Kind::Web), &HashMap::new(), &[]).unwrap();
        let mut blocks = Blocks::default();
        blocks.toggle(Block::List("trackers".into()));
        s.set_note("blocks", &blocks).unwrap();
        s.remember_blocked().unwrap();
        assert_eq!(addresses(&s), ["203.0.113.20", "203.0.113.21"]);
        assert!(s.blocked_addresses().unwrap().iter().all(|x| x.list == "trackers"));
        s.prune(31 * 86_400).unwrap();
        assert_eq!(addresses(&s).len(), 2);
        s.add_traffic(&tracked("shop.pixmoth.example", "203.0.113.21", Kind::Web), &HashMap::new(), &[]).unwrap();
        s.add_traffic(&tracked("count.pixmoth.example", "203.0.113.21", Kind::Analytics), &HashMap::new(), &[]).unwrap();
        s.remember_blocked().unwrap();
        assert_eq!(addresses(&s), ["203.0.113.20"]);
        assert_eq!(s.list_cover().unwrap().left_alone("trackers"), 1);
        s.set_note("blocks", &Blocks::default()).unwrap();
        s.remember_blocked().unwrap();
        assert!(addresses(&s).is_empty());
    }

    #[test]
    fn a_blocked_name_gains_new_addresses_and_drops_ones_it_left_long_ago() {
        use crate::blocks::{Block, Blocks};
        let day = 86_400;
        let mut s = temp();
        s.add_traffic(&sent_to("a.example", "Alpha", "203.0.113.5", 0), &HashMap::new(), &[]).unwrap();
        let mut blocks = Blocks::default();
        blocks.toggle(Block::Company("Alpha".into()));
        s.set_note("blocks", &blocks).unwrap();
        s.remember_blocked().unwrap();
        s.looked_up("a.example", &["203.0.113.8".into()], 29 * day).unwrap();
        s.prune(29 * day).unwrap();
        assert_eq!(addresses(&s), ["203.0.113.5", "203.0.113.8"]);
        assert!(s.blocked_addresses().unwrap().iter().all(|x| x.company == "Alpha"));
        s.looked_up("a.example", &["203.0.113.8".into()], 31 * day).unwrap();
        s.remember_blocked().unwrap();
        assert_eq!(addresses(&s), ["203.0.113.8"]);
    }

    fn seen(agent: &str, access: crate::agents::Access, what: &str) -> crate::agents::Seen {
        crate::agents::Seen { agent: agent.into(), access, what: what.into() }
    }

    #[test]
    fn agent_counts_add_up_across_saves_and_old_hours_are_pruned() {
        use crate::agents::Access;
        let mut store = temp();
        let first: HashMap<_, _> = [((10, seen("pairloom", Access::Program, "git")), 3), ((10, seen("pairloom", Access::Started, "Pairloom")), 1)].into();
        let second: HashMap<_, _> = [((10, seen("pairloom", Access::Program, "git")), 4), ((12, seen("codewren", Access::Program, "rg")), 2)].into();
        store.add_agent_counts(&first).unwrap();
        store.add_agent_counts(&second).unwrap();
        let all = store.agent_counts_in(0, i64::MAX).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], (10, seen("pairloom", Access::Program, "git"), 7));
        assert_eq!(store.agent_counts_in(11, 13).unwrap(), vec![(12, seen("codewren", Access::Program, "rg"), 2)]);
        store.prune(11 * 3600).unwrap();
        assert_eq!(store.agent_counts_in(0, i64::MAX).unwrap().len(), 1);
        store.erase_traffic().unwrap();
        assert!(store.agent_counts_in(0, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn an_install_keeps_where_it_connected_and_how_it_ended() {
        let mut store = temp();
        let c = crate::installs::Command { tool: "packhouse".into(), verb: "install".into() };
        let first = store.start_install(&c, 1_000, 40, Some("pairloom")).unwrap();
        assert_eq!(store.start_install(&c, 1_000, 40, Some("pairloom")).unwrap(), first);
        let second = store.start_install(&c, 2_000, 41, None).unwrap();
        let amount = |sent: i64| Amount { sent, received: 10, connections: 1 };
        store.add_install_sends(&[((first, "registry.packhouse.example".to_string(), "Packhouse".to_string()), amount(5))].into()).unwrap();
        store.add_install_sends(&[((first, "registry.packhouse.example".to_string(), "Packhouse".to_string()), amount(7)), ((first, "203.0.113.9".to_string(), String::new()), amount(1))].into()).unwrap();
        store.add_install_sends(&[((first, "203.0.113.9".to_string(), String::new()), Amount { sent: -1, received: -10, connections: -1 }), ((first, "hooks.chatterbox.example".to_string(), String::new()), amount(1))].into()).unwrap();
        store.end_installs(&[first], 1_048).unwrap();
        store.lose_installs(&[]).unwrap();
        let all = store.installs_in(0, i64::MAX).unwrap();
        assert_eq!(all.iter().map(|i| (i.id, i.ended, i.agent.as_deref())).collect::<Vec<_>>(), [(second, crate::installs::LOST, None), (first, 1_048, Some("pairloom"))]);
        assert_eq!(all[1].sends.iter().map(|s| (s.server.as_str(), s.amount.sent)).collect::<Vec<_>>(), [("registry.packhouse.example", 12), ("hooks.chatterbox.example", 1)]);
        assert_eq!(store.installs_in(1_500, i64::MAX).unwrap().len(), 1);
        store.prune(1_500).unwrap();
        assert_eq!(store.installs_in(0, i64::MAX).unwrap().len(), 1);
        store.erase_traffic().unwrap();
        assert!(store.installs_in(0, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn each_run_keeps_one_span_that_grows() {
        let store = temp();
        store.beat(1_000, 1_005).unwrap();
        store.beat(1_000, 1_900).unwrap();
        store.beat(5_000, 5_005).unwrap();
        assert_eq!(store.spans().unwrap(), vec![(1_000, 1_900), (5_000, 5_005)]);
        store.prune(2_000).unwrap();
        assert_eq!(store.spans().unwrap(), vec![(5_000, 5_005)]);
        store.erase_traffic().unwrap();
        assert!(store.spans().unwrap().is_empty());
    }

    #[test]
    fn a_database_from_before_agents_gains_the_column_and_keeps_its_apps() {
        let path = std::env::temp_dir().join(format!("trmbl-test-{}.db", rand::random::<u64>()));
        let key = fresh_key();
        drop(Store::open_at(&path, &key).unwrap());
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "key", format!("x'{key}'")).unwrap();
        db.execute_batch("ALTER TABLE apps DROP COLUMN agent; INSERT INTO apps (id, name, class, path, signer) VALUES ('/opt/tools/pairloom', 'pairloom', 'tool', '/opt/tools/pairloom', 'unsigned');").unwrap();
        drop(db);
        let store = Store::open_at(&path, &key).unwrap();
        let mut app = store.apps().unwrap().remove("/opt/tools/pairloom").unwrap();
        assert_eq!(app.agent, None);
        app.agent = Some("pairloom".into());
        store.save_app(&app).unwrap();
        app.agent = None;
        store.save_app(&app).unwrap();
        assert_eq!(store.apps().unwrap()["/opt/tools/pairloom"].agent.as_deref(), Some("pairloom"));
    }

    #[test]
    fn connections_are_summed_per_app_and_hour_without_local_ones() {
        let mut store = temp();
        let bucket = |hour: i64, host: &str, lan: bool| Bucket {
            hour,
            app: "pairloom".into(),
            process: "pairloom".into(),
            company: "Northmodel".into(),
            host: host.into(),
            likely: String::new(),
            address: "203.0.113.9".into(),
            port: 443,
            udp: false,
            kind: crate::kinds::Kind::Web,
            basis: crate::kinds::Basis::Name,
            wire: crate::kinds::Wire::Tls,
            lan,
        };
        let amount = |connections: i64| Amount { sent: 1, received: 1, connections };
        let traffic: HashMap<Bucket, Amount> = [(bucket(10, "a.northmodel.example", false), amount(3)), (bucket(10, "b.northmodel.example", false), amount(4)), (bucket(10, "printer.local", true), amount(50)), (bucket(11, "a.northmodel.example", false), amount(1))].into();
        store.add_traffic(&traffic, &HashMap::new(), &[]).unwrap();
        assert_eq!(store.connections_by_hour(0, i64::MAX).unwrap(), vec![(10, "pairloom".to_string(), 7), (11, "pairloom".to_string(), 1)]);
        assert_eq!(store.connections_by_hour(11, 12).unwrap(), vec![(11, "pairloom".to_string(), 1)]);
    }

    #[test]
    fn erasing_traffic_also_forgets_what_was_watched() {
        let s = temp();
        s.watch("startup", "/a.plist", &1, 1).unwrap();
        s.set_note("startup_seen", &true).unwrap();
        s.set_note("keep_days", &90i64).unwrap();
        s.erase_traffic().unwrap();
        assert!(s.watched::<i64>("startup").unwrap().is_empty());
        assert_eq!(s.note::<bool>("startup_seen"), None);
        assert_eq!(s.note::<i64>("keep_days"), Some(90));
    }

    #[test]
    fn adds_and_moves_traffic() {
        let mut s = temp();
        let b = |company: &str| Bucket {
            hour: 5,
            app: "a".into(),
            process: String::new(),
            company: company.into(),
            host: String::new(),
            likely: String::new(),
            address: String::new(),
            port: 443,
            udp: false,
            kind: Kind::Web,
            basis: Basis::Name,
            wire: Wire::Tls,
            lan: false,
        };
        let a = |sent, connections| Amount { sent, received: 0, connections };
        s.add_traffic(&HashMap::from([(b("x"), a(10, 1))]), &HashMap::from([((1, "a".into()), 10)]), &[]).unwrap();
        s.add_traffic(&HashMap::from([(b("x"), a(-10, -1)), (b("y"), a(10, 1))]), &HashMap::new(), &[]).unwrap();
        let rows = s.traffic_since(0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].0.company.as_str(), rows[0].1.sent), ("y", 10));
        s.erase_everything().unwrap();
        assert!(s.traffic_since(0).unwrap().is_empty());
    }
    #[test]
    fn a_database_made_by_build_42_opens_and_gains_the_new_tables() {
        let path = std::env::temp_dir().join(format!("trmbl-test-{}.db", rand::random::<u64>()));
        let key = fresh_key();
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "key", format!("x'{key}'")).unwrap();
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS apps (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, class TEXT NOT NULL, path TEXT NOT NULL, bundle_id TEXT, via TEXT, signer TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS traffic (
                hour INTEGER NOT NULL, app TEXT NOT NULL, process TEXT NOT NULL, company TEXT NOT NULL, host TEXT NOT NULL,
                likely TEXT NOT NULL, address TEXT NOT NULL, port INTEGER NOT NULL, udp INTEGER NOT NULL, kind TEXT NOT NULL,
                basis TEXT NOT NULL, wire TEXT NOT NULL, lan INTEGER NOT NULL,
                sent INTEGER NOT NULL, received INTEGER NOT NULL, connections INTEGER NOT NULL,
                PRIMARY KEY (hour, app, process, company, host, likely, address, port, udp, kind, basis, wire, lan)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS sends (
                id INTEGER PRIMARY KEY, at INTEGER NOT NULL, app TEXT NOT NULL, process TEXT NOT NULL, company TEXT NOT NULL,
                host TEXT NOT NULL, likely TEXT NOT NULL, address TEXT NOT NULL, port INTEGER NOT NULL, udp INTEGER NOT NULL,
                kind TEXT NOT NULL, basis TEXT NOT NULL, wire TEXT NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS sends_at ON sends (at);
             CREATE TABLE IF NOT EXISTS servers (server TEXT PRIMARY KEY, first INTEGER NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS okay (server TEXT PRIMARY KEY) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS pulse (
                minute INTEGER NOT NULL, app TEXT NOT NULL, sent INTEGER NOT NULL, PRIMARY KEY (minute, app)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS findings (
                app TEXT NOT NULL, host TEXT NOT NULL, what TEXT NOT NULL, place TEXT NOT NULL, encrypted INTEGER NOT NULL,
                company TEXT NOT NULL, yours INTEGER NOT NULL,
                at INTEGER NOT NULL, times INTEGER NOT NULL,
                PRIMARY KEY (app, host, what, place, encrypted)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS notes (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS removals (
                id INTEGER PRIMARY KEY, broker TEXT NOT NULL, kind TEXT NOT NULL, url TEXT NOT NULL, status TEXT NOT NULL,
                sent_at INTEGER, follow_up_at INTEGER, updated_at INTEGER NOT NULL, UNIQUE (broker, kind, url));
             CREATE TABLE IF NOT EXISTS removal_events (
                id INTEGER PRIMARY KEY, removal INTEGER NOT NULL REFERENCES removals (id) ON DELETE CASCADE,
                at INTEGER NOT NULL, note TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS breaches (
                id INTEGER PRIMARY KEY, name TEXT NOT NULL, site TEXT NOT NULL, date TEXT NOT NULL, stealer INTEGER NOT NULL,
                classes TEXT NOT NULL, done TEXT NOT NULL, added_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS notices (
                key TEXT PRIMARY KEY, area TEXT NOT NULL, level TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL,
                todo TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL, okay INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS watched (
                kind TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
                PRIMARY KEY (kind, key)) WITHOUT ROWID;",
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO apps VALUES ('/opt/tools/pairloom', 'pairloom', 'tool', '/opt/tools/pairloom', NULL, NULL, 'unsigned');
             INSERT INTO traffic VALUES (5, '/opt/tools/pairloom', '', 'Loomworks', 'api.loomworks.example', '', '203.0.113.9', 443, 0, 'web', 'name', 'tls', 0, 10, 20, 1);
             INSERT INTO notes VALUES ('keep_days', '30');",
        )
        .unwrap();
        drop(db);
        let mut store = Store::open_at(&path, &key).unwrap();
        assert_eq!(store.apps().unwrap()["/opt/tools/pairloom"].agent, None);
        assert_eq!(store.traffic_since(0).unwrap().len(), 1);
        assert!(store.blocked_addresses().unwrap().is_empty());
        assert!(store.spans().unwrap().is_empty());
        assert!(store.installs_in(0, i64::MAX).unwrap().is_empty());
        assert!(store.agent_counts_in(0, i64::MAX).unwrap().is_empty());
        store.remember_blocked().unwrap();
        store.add_install_sends(&HashMap::new()).unwrap();
        store.add_agent_counts(&HashMap::new()).unwrap();
        drop(store);
        let again = Store::open_at(&path, &key).unwrap();
        assert_eq!(again.traffic_since(0).unwrap().len(), 1);
    }
}
