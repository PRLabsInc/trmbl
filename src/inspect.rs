use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

const MAX_DECODED: u64 = 8 * 1024 * 1024;
const MAX_LEAVES: usize = 6000;
const MAX_PREVIEW: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    PrivateKey,
    Password,
    Card,
    Email,
    Phone,
    Name,
    Address,
    BirthDate,
    Location,
    Token,
    Cookie,
    DeviceId,
    ComputerName,
    AccountName,
    FilePath,
    SystemDetails,
    Prompt,
    Code,
    FileUpload,
    Media,
    Events,
    ErrorReport,
}

impl What {
    pub fn label(self) -> &'static str {
        match self {
            What::PrivateKey => "A secret key",
            What::Password => "A password",
            What::Card => "A card number",
            What::Email => "An email address",
            What::Phone => "A phone number",
            What::Name => "A person's name",
            What::Address => "A street address",
            What::BirthDate => "A date of birth",
            What::Location => "A location",
            What::Token => "A sign-in token",
            What::Cookie => "Cookies that identify you",
            What::DeviceId => "An ID for this Mac or install",
            What::ComputerName => "This Mac's name",
            What::AccountName => "Your Mac account name",
            What::FilePath => "File paths from this Mac",
            What::SystemDetails => "Details about this Mac",
            What::Prompt => "A prompt or chat with an AI",
            What::Code => "Source code",
            What::FileUpload => "A file",
            What::Media => "An image, audio or video",
            What::Events => "Usage events",
            What::ErrorReport => "An error report",
        }
    }

    pub fn id(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(s)) => s,
            _ => String::new(),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(id.to_string())).ok()
    }

    pub fn serious(self) -> bool {
        matches!(
            self,
            What::PrivateKey | What::Password | What::Card | What::Address | What::BirthDate | What::Location | What::Phone
        )
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Me {
    pub computer_names: Vec<String>,
    pub account: String,
    pub home: String,
    pub device_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub what: What,
    pub place: String,
    pub yours: bool,
}

pub struct Exchange<'a> {
    pub target: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

struct Leaf {
    place: String,
    key: String,
    value: String,
}

fn patterns() -> &'static [(What, Regex)] {
    static P: OnceLock<Vec<(What, Regex)>> = OnceLock::new();
    P.get_or_init(|| {
        let build = |what, re: &str| (what, Regex::new(re).expect("pattern"));
        vec![
            build(What::PrivateKey, r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
            build(
                What::PrivateKey,
                r"\b(sk-ant-[A-Za-z0-9_-]{20,}|sk-(proj-)?[A-Za-z0-9_-]{32,}|AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{50,}|xox[baprs]-[A-Za-z0-9-]{10,}|sk_live_[A-Za-z0-9]{20,}|AIza[0-9A-Za-z_-]{35})",
            ),
            build(What::Token, r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"),
            build(What::Email, r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b"),
            build(What::FilePath, r"(/Users/[^/\s]+/|/Volumes/[^/\s]+/|file:///Users/)"),
        ]
    })
}

pub fn read(exchange: &Exchange, me: &Me) -> Vec<Found> {
    let header = |name: &str| {
        exchange.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).unwrap_or("")
    };
    let mut leaves = vec![];
    let mut found = vec![];
    for (name, value) in exchange.headers {
        header_leaf(&name.to_lowercase(), value, &mut leaves, &mut found);
    }
    if let Some((_, query)) = exchange.target.split_once('?') {
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            leaves.push(Leaf { place: format!("link, {k}"), key: k.to_string(), value: v.to_string() });
        }
    }
    let body = decode(exchange.body, header("content-encoding"));
    body_leaves(&body, header("content-type"), &mut leaves, &mut found);
    leaves.truncate(MAX_LEAVES);
    for leaf in &leaves {
        judge(leaf, me, &mut found);
    }
    shapes(exchange.target, &leaves, &mut found);
    merge(found)
}

fn header_leaf(name: &str, value: &str, leaves: &mut Vec<Leaf>, found: &mut Vec<Found>) {
    let place = format!("header, {name}");
    match name {
        "authorization" | "proxy-authorization" | "x-api-key" | "x-auth-token" | "x-goog-api-key" | "api-key" => {
            found.push(Found { what: What::Token, place, yours: false });
        }
        "cookie" => found.push(Found { what: What::Cookie, place, yours: false }),
        "user-agent" => found.push(Found { what: What::SystemDetails, place, yours: false }),
        "host" | "accept" | "accept-encoding" | "content-type" | "content-length" | "connection" | "referer" | "origin" => {}
        _ => leaves.push(Leaf { place, key: name.to_string(), value: value.to_string() }),
    }
}

pub fn decode(body: &[u8], encoding: &str) -> Vec<u8> {
    let mut data = body.to_vec();
    for step in encoding.split(',').rev().map(str::trim) {
        let mut out = vec![];
        let ok = match step.to_lowercase().as_str() {
            "gzip" | "x-gzip" => flate2::read::MultiGzDecoder::new(&data[..]).take(MAX_DECODED).read_to_end(&mut out).is_ok(),
            "deflate" => flate2::read::ZlibDecoder::new(&data[..]).take(MAX_DECODED).read_to_end(&mut out).is_ok(),
            "br" => brotli::Decompressor::new(&data[..], 8192).take(MAX_DECODED).read_to_end(&mut out).is_ok(),
            "zstd" => zstd::stream::read::Decoder::new(&data[..])
                .map(|d| d.take(MAX_DECODED).read_to_end(&mut out).is_ok())
                .unwrap_or(false),
            _ => continue,
        };
        if !ok && out.is_empty() {
            return data;
        }
        data = out;
    }
    if data.starts_with(&[0x1f, 0x8b]) {
        let mut out = vec![];
        let _ = flate2::read::MultiGzDecoder::new(&data[..]).take(MAX_DECODED).read_to_end(&mut out);
        if !out.is_empty() {
            return out;
        }
    }
    data
}

fn body_leaves(body: &[u8], content_type: &str, leaves: &mut Vec<Leaf>, found: &mut Vec<Found>) {
    if body.is_empty() {
        return;
    }
    let kind = content_type.to_lowercase();
    if kind.starts_with("multipart/") {
        if let Ok(boundary) = multer::parse_boundary(content_type) {
            multipart(body, &boundary, leaves, found);
            return;
        }
    }
    if ["image/", "audio/", "video/"].iter().any(|p| kind.starts_with(p)) {
        found.push(Found { what: What::Media, place: format!("upload, {}", kind.split(';').next().unwrap_or("")), yours: false });
        return;
    }
    let Ok(text) = std::str::from_utf8(body) else {
        binary(body, leaves, found);
        return;
    };
    if kind.contains("x-www-form-urlencoded") {
        for (k, v) in url::form_urlencoded::parse(body) {
            leaves.push(Leaf { place: format!("form, {k}"), key: k.to_string(), value: v.to_string() });
        }
        return;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        walk(&value, "", "", leaves);
        return;
    }
    let lines: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if !lines.is_empty() {
        for value in lines {
            walk(&value, "", "", leaves);
        }
        return;
    }
    leaves.push(Leaf { place: "text".into(), key: String::new(), value: text.chars().take(200_000).collect() });
}

fn walk(value: &serde_json::Value, path: &str, key: &str, leaves: &mut Vec<Leaf>) {
    if leaves.len() >= MAX_LEAVES {
        return;
    }
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let next = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                walk(v, &next, k, leaves);
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                walk(v, path, key, leaves);
            }
        }
        serde_json::Value::Null => {}
        serde_json::Value::String(s) => {
            if (s.starts_with('{') || s.starts_with('[')) && s.len() > 8 {
                if let Ok(inner @ (serde_json::Value::Object(_) | serde_json::Value::Array(_))) = serde_json::from_str(s) {
                    walk(&inner, path, key, leaves);
                    return;
                }
            }
            leaves.push(Leaf { place: path.to_string(), key: key.to_string(), value: s.clone() });
        }
        other => leaves.push(Leaf { place: path.to_string(), key: key.to_string(), value: other.to_string() }),
    }
}

fn multipart(body: &[u8], boundary: &str, leaves: &mut Vec<Leaf>, found: &mut Vec<Found>) {
    let marker = format!("--{boundary}").into_bytes();
    let mut at = 0;
    while let Some(start) = find(&body[at..], &marker) {
        let begin = at + start + marker.len();
        let end = find(&body[begin..], &marker).map(|e| begin + e).unwrap_or(body.len());
        let part = &body[begin..end];
        at = end;
        let Some(split) = find(part, b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&part[..split]).to_string();
        let name = attribute(&head, "name=\"").unwrap_or_default();
        match attribute(&head, "filename=\"") {
            Some(file) => {
                let ext = file.rsplit_once('.').map(|(_, e)| format!(".{e} file")).unwrap_or_else(|| "file".into());
                found.push(Found { what: What::FileUpload, place: format!("upload, {ext}"), yours: false });
                if let Ok(text) = std::str::from_utf8(&part[split + 4..]) {
                    leaves.push(Leaf { place: format!("inside the {ext}"), key: String::new(), value: text.chars().take(200_000).collect() });
                }
            }
            None => {
                let value = String::from_utf8_lossy(&part[split + 4..]).trim().to_string();
                leaves.push(Leaf { place: format!("form, {name}"), key: name, value });
            }
        }
        if at >= body.len() {
            break;
        }
    }
}

fn attribute(head: &str, prefix: &str) -> Option<String> {
    let at = head.match_indices(prefix).map(|(i, _)| i).find(|i| *i == 0 || !head.as_bytes()[i - 1].is_ascii_alphanumeric())?;
    let rest = &head[at + prefix.len()..];
    Some(rest.split('"').next()?.to_string())
}

pub fn preview(exchange: &Exchange) -> String {
    let secret = |name: &str| {
        let squashed: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        ["authorization", "cookie", "token", "apikey", "password", "passwd", "secret", "passphrase", "credential", "session"]
            .iter()
            .any(|w| squashed.contains(w))
    };
    let mut out = String::new();
    for (name, value) in exchange.headers {
        let value = if secret(name) { "•••• hidden" } else { value.as_str() };
        out += &format!("{name}: {value}\n");
    }
    let encoding = exchange.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-encoding")).map(|(_, v)| v.as_str()).unwrap_or("");
    let body = decode(exchange.body, encoding);
    if body.is_empty() {
        return out;
    }
    out.push('\n');
    match std::str::from_utf8(&body) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(mut value) => {
                mask(&mut value, &secret);
                out += &serde_json::to_string_pretty(&value).unwrap_or_default();
            }
            Err(_) => out += text,
        },
        Err(_) => {
            let (mut leaves, mut found) = (vec![], vec![]);
            binary(&body, &mut leaves, &mut found);
            out += &format!("{} bytes of binary data. Readable text in it:\n", body.len());
            for leaf in leaves.iter().take(400) {
                out += &leaf.value;
                out.push('\n');
            }
        }
    }
    let mut out: String = out.chars().take(MAX_PREVIEW).collect();
    for (what, pattern) in patterns() {
        if matches!(what, What::PrivateKey | What::Token) {
            out = pattern.replace_all(&out, "•••• hidden").into_owned();
        }
    }
    out
}

fn mask(value: &mut serde_json::Value, secret: &dyn Fn(&str) -> bool) {
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if v.is_string() && secret(k) {
                    *v = serde_json::Value::String("•••• hidden".into());
                } else {
                    mask(v, secret);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| mask(v, secret)),
        _ => {}
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn binary(body: &[u8], leaves: &mut Vec<Leaf>, found: &mut Vec<Found>) {
    let magic: [(&[u8], &str); 5] =
        [(b"\x89PNG", "PNG image"), (b"\xff\xd8\xff", "JPEG image"), (b"PK\x03\x04", "archive"), (b"%PDF", "PDF"), (b"OggS", "audio")];
    if let Some((_, name)) = magic.iter().find(|(m, _)| body.starts_with(m)) {
        let what = if name.contains("image") || *name == "audio" { What::Media } else { What::FileUpload };
        found.push(Found { what, place: format!("upload, {name}"), yours: false });
        return;
    }
    let mut run = String::new();
    for b in body.iter().take(1024 * 1024).chain(std::iter::once(&0)) {
        if (0x20..0x7f).contains(b) {
            run.push(*b as char);
            continue;
        }
        if run.len() >= 6 {
            leaves.push(Leaf { place: "binary data".into(), key: String::new(), value: std::mem::take(&mut run) });
        }
        run.clear();
        if leaves.len() >= MAX_LEAVES {
            return;
        }
    }
}

fn judge(leaf: &Leaf, me: &Me, found: &mut Vec<Found>) {
    let place = || leaf.place.clone();
    let key = leaf.key.to_lowercase().replace(['-', '.'], "_");
    let squashed: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let value = leaf.value.trim();
    let lower = value.to_lowercase();
    if value.is_empty() {
        return;
    }
    let mut add = |what, yours| found.push(Found { what, place: place(), yours });

    for (what, pattern) in patterns() {
        if let Some(hit) = pattern.find(value) {
            let mine = match what {
                What::Email => {
                    let hit = hit.as_str().to_lowercase();
                    if ["example.com", "sentry.io"].iter().any(|d| hit.ends_with(&format!("@{d}"))) {
                        continue;
                    }
                    false
                }
                What::FilePath => !me.home.is_empty() && value.contains(&me.home),
                _ => false,
            };
            add(*what, mine);
        }
    }
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if ["phone", "phonenumber", "mobile", "msisdn"].contains(&squashed.as_str()) && (7..=15).contains(&digits.len()) {
        add(What::Phone, false);
    }
    if ["fullname", "firstname", "lastname", "givenname", "familyname", "displayname", "realname"].contains(&squashed.as_str()) {
        add(What::Name, false);
    }
    if ["streetaddress", "addressline1", "street", "homeaddress", "postaladdress"].contains(&squashed.as_str()) {
        add(What::Address, false);
    }
    if ["birthdate", "dateofbirth", "dob", "birthday"].contains(&squashed.as_str()) {
        add(What::BirthDate, false);
    }
    if me.computer_names.iter().any(|n| n.len() > 3 && lower.contains(&n.to_lowercase())) {
        add(What::ComputerName, true);
    }
    if me.account.len() > 3 && contains_word(&lower, &me.account.to_lowercase()) && !value.contains(&me.home) {
        add(What::AccountName, true);
    }
    if me.device_ids.iter().any(|d| d.len() > 6 && lower.contains(&d.to_lowercase())) {
        add(What::DeviceId, true);
    } else if is_id_key(&squashed) && value.len() >= 8 {
        add(What::DeviceId, false);
    }
    if ["password", "passwd", "pwd", "passphrase", "currentpassword", "newpassword"].contains(&squashed.as_str()) {
        add(What::Password, false);
    }
    if ["accesstoken", "refreshtoken", "idtoken", "apikey", "authtoken", "sessiontoken", "clientsecret", "bearertoken"]
        .contains(&squashed.as_str())
        && value.len() > 8
    {
        add(What::Token, false);
    }
    if (13..=19).contains(&digits.len()) && (squashed.contains("card") || squashed == "pan" || squashed == "number") && luhn(&digits) {
        add(What::Card, false);
    }
    if is_latitude_key(&squashed) && value.parse::<f64>().is_ok_and(|v| v.abs() <= 90.0 && v != 0.0) {
        add(What::Location, false);
    }
    if is_system_key(&squashed) {
        add(What::SystemDetails, false);
    }
    if looks_like_code(value) {
        add(What::Code, false);
    }
}

fn is_id_key(key: &str) -> bool {
    [
        "deviceid", "machineid", "installid", "installationid", "clientid", "distinctid", "anonymousid", "uuid", "idfa", "idfv",
        "devicetoken", "hardwareuuid", "serialnumber", "visitorid", "userpseudoid", "sessionid", "telemetrymachineid",
        "macmachineid", "devdeviceid", "fingerprint", "cid", "instanceid", "stableid", "deviceuuid", "advertisingid",
    ]
    .contains(&key)
}

fn is_system_key(key: &str) -> bool {
    [
        "os", "osversion", "osname", "platform", "platformversion", "devicemodel", "model", "modelidentifier", "arch", "cpu",
        "cpucount", "memorysize", "screenwidth", "screenheight", "screensize", "timezone", "locale", "language", "kernel",
        "kernelversion", "hardware", "machine", "appversion", "nodeversion", "ostype", "osrelease", "terminal", "shell",
    ]
    .contains(&key)
}

fn is_latitude_key(key: &str) -> bool {
    ["lat", "latitude", "geolat", "locationlat", "locationlatitude"].contains(&key)
}

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn luhn(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = (b - b'0') as u32;
            match (i % 2, d * 2) {
                (0, _) => d,
                (_, x) if x > 9 => x - 9,
                (_, x) => x,
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn looks_like_code(value: &str) -> bool {
    if value.len() < 80 || !value.contains('\n') {
        return false;
    }
    let marks = ["fn ", "def ", "class ", "import ", "const ", "func ", "#include", "public ", "return ", "=> {", "});", "SELECT "];
    marks.iter().filter(|m| value.contains(**m)).count() >= 3
}

fn shapes(target: &str, leaves: &[Leaf], found: &mut Vec<Found>) {
    let path = target.split('?').next().unwrap_or("").to_lowercase();
    let has = |names: &[&str]| leaves.iter().find(|l| names.contains(&l.place.as_str()));
    let chatty = ["messages.content", "messages.content.text", "prompt", "input.content.text", "contents.parts.text", "input"];
    if let Some(leaf) = has(&chatty) {
        if leaves.iter().any(|l| l.key == "model" || l.key == "max_tokens") || path.contains("generatecontent") || path.contains("chat") {
            found.push(Found { what: What::Prompt, place: leaf.place.clone(), yours: false });
        }
    }
    let event_keys = ["event", "event_name", "eventname", "events.name", "events.event", "batch.event", "events.event_name", "events.eventname"];
    let event = leaves.iter().find(|l| event_keys.contains(&l.place.to_lowercase().as_str()));
    let event_path = ["/track", "/collect", "/events", "/telemetry", "/batch", "/analytics", "/log_event", "/rgstr", "/metrics"]
        .iter()
        .any(|p| path.contains(p));
    match (event, event_path) {
        (Some(leaf), _) => found.push(Found { what: What::Events, place: leaf.place.clone(), yours: false }),
        (None, true) if !leaves.is_empty() => {
            found.push(Found { what: What::Events, place: "the address it was sent to".into(), yours: false });
        }
        _ => {}
    }
    let errors = ["exception.values.type", "exception.values.value", "stacktrace", "stack_trace", "exception.type", "error.stack"];
    if let Some(leaf) = has(&errors) {
        found.push(Found { what: What::ErrorReport, place: leaf.place.clone(), yours: false });
    }
}

fn merge(found: Vec<Found>) -> Vec<Found> {
    let mut best: BTreeMap<What, Found> = BTreeMap::new();
    for f in found {
        let f = Found { place: safe_place(&f.place), ..f };
        match best.get_mut(&f.what) {
            Some(old) if !old.yours && f.yours => *old = f,
            Some(_) => {}
            None => {
                best.insert(f.what, f);
            }
        }
    }
    best.into_values().collect()
}

fn safe_place(place: &str) -> String {
    let (lead, rest) = match place.split_once(", ") {
        Some((lead, rest)) => (format!("{lead}, "), rest),
        None => (String::new(), place),
    };
    let plain = |part: &str| {
        part.len() <= 40
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "_- ".contains(c))
            && part.chars().filter(char::is_ascii_digit).count() <= 4
    };
    let kept: Vec<&str> = rest
        .split('.')
        .map(|part| if plain(part) { part } else { "a field named after a value" })
        .collect();
    let text = format!("{lead}{}", kept.join("."));
    text.chars().take(120).collect()
}

pub struct PlainRead {
    pub method: String,
    pub path: String,
    pub found: Vec<Found>,
    pub preview: String,
}

pub fn read_plain(bytes: &[u8], me: &Me) -> Option<PlainRead> {
    let mut headers = [httparse::EMPTY_HEADER; 96];
    let mut request = httparse::Request::new(&mut headers);
    let body_at = match request.parse(bytes).ok()? {
        httparse::Status::Complete(n) => n,
        httparse::Status::Partial => return None,
    };
    let pairs: Vec<(String, String)> =
        request.headers.iter().map(|h| (h.name.to_string(), String::from_utf8_lossy(h.value).to_string())).collect();
    let target = request.path?.to_string();
    let exchange = Exchange { target: &target, headers: &pairs, body: &bytes[body_at..] };
    Some(PlainRead {
        method: request.method?.to_string(),
        path: target.split('?').next().unwrap_or("").to_string(),
        found: read(&exchange, me),
        preview: preview(&exchange),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Me {
        Me {
            computer_names: vec!["Anas-MacBook".into()],
            account: "anasample".into(),
            home: "/Users/anasample".into(),
            device_ids: vec!["A1B2C3D4-0000-1111".into()],
        }
    }

    fn post(target: &str, kind: &str, body: &[u8]) -> Vec<Found> {
        let headers = vec![("Content-Type".to_string(), kind.to_string())];
        read(&Exchange { target, headers: &headers, body }, &me())
    }

    fn has(found: &[Found], what: What, yours: bool) -> bool {
        found.iter().any(|f| f.what == what && f.yours == yours)
    }

    #[test]
    fn finds_personal_details_in_json() {
        let f = post(
            "/v1/profile",
            "application/json",
            br#"{"user":{"email":"Ana@sample.test","phone":"+1 415 555 0132","full_name":"Ana Sample","street":"12 Elm Street","dob":"1990-04-02"},"geo":{"lat":37.77},"host":"anas-macbook.local","cwd":"/Users/anasample/secret","hw":"a1b2c3d4-0000-1111"}"#,
        );
        for what in [What::Email, What::Phone, What::Name, What::Address, What::BirthDate] {
            assert!(has(&f, what, false), "{what:?} in {f:?}");
        }
        for what in [What::ComputerName, What::FilePath, What::DeviceId] {
            assert!(has(&f, what, true), "{what:?} in {f:?}");
        }
        assert!(has(&f, What::Location, false));
        assert_eq!(f.iter().find(|x| x.what == What::Email).unwrap().place, "user.email");
    }

    #[test]
    fn finds_secrets_tokens_and_cards() {
        let key = format!("-----BEGIN {} KEY-----", "PRIVATE");
        let body = format!(r#"{{"password":"hunter2","card_number":"4111111111111111","blob":"{key}"}}"#);
        let f = post("/pay", "application/json", body.as_bytes());
        assert!(has(&f, What::Password, false) && has(&f, What::Card, false) && has(&f, What::PrivateKey, false));
        let headers = vec![("Authorization".into(), "Bearer x".into()), ("Cookie".into(), "a=b".into())];
        let f = read(&Exchange { target: "/", headers: &headers, body: b"" }, &me());
        assert!(has(&f, What::Token, false) && has(&f, What::Cookie, false));
    }

    #[test]
    fn recognises_prompts_events_errors_and_uploads() {
        let f = post("/v1/messages", "application/json", br#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":"hi"}]}"#);
        assert!(has(&f, What::Prompt, false));
        let f = post("/batch", "application/json", br#"{"batch":[{"event":"clicked","distinct_id":"abcdefgh1"}]}"#);
        assert!(has(&f, What::Events, false) && has(&f, What::DeviceId, false));
        let f = post("/api/1/envelope/", "text/plain", b"{\"sdk\":{}}\n{\"type\":\"event\"}\n{\"exception\":{\"values\":[{\"type\":\"E\"}]}}");
        assert!(has(&f, What::ErrorReport, false));
        let body = b"--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"tax.pdf\"\r\n\r\n%PDF\r\n--b\r\nContent-Disposition: form-data; name=\"who\"\r\n\r\nana@sample.test\r\n--b--\r\n";
        let f = post("/up", "multipart/form-data; boundary=b", body);
        assert!(has(&f, What::FileUpload, false) && has(&f, What::Email, false));
        assert!(f.iter().any(|x| x.place == "upload, .pdf file"));
    }

    #[test]
    fn reads_compressed_and_binary_bodies() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        gz.write_all(br#"{"a":"ana@sample.test"}"#).unwrap();
        let body = gz.finish().unwrap();
        let headers = vec![("content-encoding".into(), "gzip".into())];
        let f = read(&Exchange { target: "/", headers: &headers, body: &body }, &me());
        assert!(has(&f, What::Email, false));
        let mut raw = vec![0x0a, 0xff, 0xfe];
        raw.extend_from_slice(b"ana@sample.test");
        raw.extend_from_slice(&[0, 0xff]);
        assert!(has(&post("/", "application/x-protobuf", &raw), What::Email, false));
        assert!(has(&post("/", "image/png", b"\x89PNG"), What::Media, false));
    }

    #[test]
    fn never_keeps_values() {
        let f = post("/v1/profile", "application/json", br#"{"user":{"email":"ana@sample.test","password":"hunter2"}}"#);
        let text = serde_json::to_string(&f).unwrap();
        assert!(!text.contains("ana@sample.test") && !text.contains("hunter2"));
    }

    #[test]
    fn field_names_that_are_themselves_values_are_not_kept() {
        let f = post("/u/ana@sample.test/track", "application/json", br#"{"members":{"ana@sample.test":{"password":"x"}},"event":"e","4155550132":{"password":"y"}}"#);
        let text = serde_json::to_string(&f).unwrap();
        assert!(!text.contains("ana@sample.test") && !text.contains("4155550132"), "{text}");
        assert!(f.iter().any(|x| x.what == What::Password && x.place.contains("a field named after a value")));
    }

    #[test]
    fn the_preview_shows_content_but_hides_secrets() {
        let headers = vec![("Authorization".into(), "Bearer abc".into()), ("X-App".into(), "one".into())];
        let body = br#"{"message":"hello","password":"hunter2","nested":[{"api_key":"k"}]}"#;
        let text = preview(&Exchange { target: "/", headers: &headers, body });
        assert!(text.contains("hello") && text.contains("X-App: one"));
        assert!(!text.contains("hunter2") && !text.contains("Bearer abc") && !text.contains("\"k\""));
    }

    #[test]
    fn stays_quiet_on_ordinary_requests() {
        let f = post("/v1/list", "application/json", br#"{"page":2,"size":50,"sort":"name"}"#);
        assert!(f.is_empty(), "{f:?}");
        let r = read_plain(b"GET /a?email=ana%40sample.test HTTP/1.1\r\nHost: h\r\n\r\n", &me()).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/a"));
        let f = r.found;
        assert!(has(&f, What::Email, false));
    }
}
