use crate::inspect::{self, Exchange, Found, Me};
use http_body_util::BodyExt;
use hudsucker::certificate_authority::RcgenAuthority;
use hudsucker::hyper::{header, Request};
use hudsucker::rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use hudsucker::rustls::crypto::aws_lc_rs;
use hudsucker::tokio_tungstenite::tungstenite::Message as WsMessage;
use hudsucker::{Body, HttpContext, HttpHandler, Proxy, RequestOrResponse, WebSocketContext, WebSocketHandler};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

const MAX_READ: usize = 8 * 1024 * 1024;
const AUTHORITY: &str = "trmbl on this Mac only";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Me { me: Me },
    StartReading { dir: PathBuf },
    Trust { dir: PathBuf, on: bool },
    OpenTerminal { dir: PathBuf, port: u16 },
    OpenApp { dir: PathBuf, path: PathBuf, bundle_id: String, port: u16, spki: String, own_profile: bool },
    Allow { socket: PathBuf },
    Disallow,
    Update { target: PathBuf, build: u64, quit: u32 },
    Stage { target: PathBuf, build: u64 },
    Fetch {
        build: u64,
    },
    Forget { socket: PathBuf },
    LookUp { servers: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Report {
    Reading { port: u16, spki: String },
    ReadingFailed { why: String },
    Opened { client_port: u16, host: String },
    Request { client_port: u16, host: String, method: String, path: String, bytes: u64, whole: bool, found: Vec<Found>, preview: String },
    LookedUp { server: String, addresses: Vec<String> },
    Launched { ok: bool, why: String },
    Trusted { on: bool, ok: bool, why: String },
    Allowed { on: bool, ok: bool, why: String },
    Updating { ok: bool, why: String },
    Staged { ok: bool, path: PathBuf },
    Fetched { ok: bool, why: String },
}

pub fn run() {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime");
    let me = Arc::new(RwLock::new(Me::default()));
    let (out, reports) = flume::unbounded::<Report>();
    std::thread::spawn(move || {
        let mut stdout = std::io::stdout().lock();
        for report in reports {
            let Ok(line) = serde_json::to_string(&report) else { continue };
            if writeln!(stdout, "{line}").and_then(|_| stdout.flush()).is_err() {
                std::process::exit(0);
            }
        }
    });
    let mut last_socket: Option<PathBuf> = None;
    let looking = Arc::new(AtomicBool::new(false));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Command>(&line) {
            Ok(Command::Me { me: new }) => {
                if let Ok(mut held) = me.write() {
                    *held = new;
                }
            }
            Ok(Command::StartReading { dir }) => {
                let (out, me) = (out.clone(), me.clone());
                runtime.spawn(async move {
                    if let Err(why) = start_reading(dir, me, out.clone()).await {
                        let _ = out.send(Report::ReadingFailed { why });
                    }
                });
            }
            Ok(Command::Allow { socket }) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let done = as_admin(&install_script(&socket.to_string_lossy()), "trmbl needs your password to set up its helper. The helper reads server names and the kind of data each app sends, and blocks only what you choose to block.");
                    let _ = out.send(allowed(true, done));
                });
            }
            Ok(Command::Disallow) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let done = as_admin(&remove_script(), "trmbl needs your password to remove its helper and any blocks it set.");
                    let _ = out.send(allowed(false, done));
                });
            }
            Ok(Command::Update { target, build, quit }) => {
                let (ok, why) = match crate::update::install(&crate::update::feed(), &target, build, quit) {
                    Ok(()) => (true, String::new()),
                    Err(e) => (false, e),
                };
                let _ = out.send(Report::Updating { ok, why });
            }
            Ok(Command::Fetch { build }) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let report = match crate::update::fetch(build) {
                        Ok(_) => Report::Fetched { ok: true, why: String::new() },
                        Err(why) => Report::Fetched { ok: false, why },
                    };
                    let _ = out.send(report);
                });
            }
            Ok(Command::Stage { target, build }) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let report = match crate::update::stage_now(&target, build) {
                        Ok(path) => Report::Staged { ok: true, path },
                        Err(_) => Report::Staged { ok: false, path: PathBuf::new() },
                    };
                    let _ = out.send(report);
                });
            }
            Ok(Command::LookUp { servers }) => {
                let (out, busy) = (out.clone(), looking.clone());
                if busy.swap(true, Ordering::SeqCst) {
                    continue;
                }
                std::thread::spawn(move || {
                    for server in servers {
                        let addresses = addresses_of(&server);
                        if !addresses.is_empty() {
                            let _ = out.send(Report::LookedUp { server, addresses });
                        }
                    }
                    busy.store(false, Ordering::SeqCst);
                });
            }
            Ok(Command::Forget { socket }) => last_socket = Some(socket),
            Ok(Command::OpenTerminal { dir, port }) => {
                let _ = out.send(launched(open_terminal(&dir, port)));
            }
            Ok(Command::OpenApp { dir, path, bundle_id, port, spki, own_profile }) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let _ = out.send(launched(open_app(&dir, &path, &bundle_id, port, &spki, own_profile)));
                });
            }
            Ok(Command::Trust { dir, on }) => {
                let out = out.clone();
                std::thread::spawn(move || {
                    let (ok, why) = match set_trust(&dir, on) {
                        Ok(()) => (true, String::new()),
                        Err(e) => (false, e),
                    };
                    let _ = out.send(Report::Trusted { on, ok, why });
                });
            }
            Err(_) => {}
        }
    }
    if let Some(socket) = last_socket {
        let _ = std::fs::remove_file(socket);
    }
    std::process::exit(0);
}

fn addresses_of(server: &str) -> Vec<String> {
    use std::net::ToSocketAddrs;
    let mut out: Vec<String> = crate::blocks::lookups(server)
        .iter()
        .filter_map(|h| (h.as_str(), 443).to_socket_addrs().ok())
        .flatten()
        .map(|a| a.ip().to_canonical().to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn allowed(on: bool, result: Result<(), String>) -> Report {
    match result {
        Ok(()) => Report::Allowed { on, ok: true, why: String::new() },
        Err(why) => Report::Allowed { on, ok: false, why },
    }
}

fn launched(result: Result<(), String>) -> Report {
    match result {
        Ok(()) => Report::Launched { ok: true, why: String::new() },
        Err(why) => Report::Launched { ok: false, why },
    }
}

fn variables(dir: &str, port: u16) -> Vec<(String, String)> {
    let proxy = format!("http://127.0.0.1:{port}");
    let mut out = vec![];
    for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
        out.push((name.to_string(), proxy.clone()));
    }
    for name in ["NO_PROXY", "no_proxy"] {
        out.push((name.to_string(), "localhost,127.0.0.1,::1".to_string()));
    }
    out.push(("NODE_USE_ENV_PROXY".into(), "1".into()));
    for name in ["NODE_EXTRA_CA_CERTS", "DENO_CERT"] {
        out.push((name.to_string(), format!("{dir}/trmbl.pem")));
    }
    for name in ["SSL_CERT_FILE", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "GIT_SSL_CAINFO", "CARGO_HTTP_CAINFO", "AWS_CA_BUNDLE", "PIP_CERT"] {
        out.push((name.to_string(), format!("{dir}/bundle.pem")));
    }
    out
}

pub fn terminal_script(dir: &str, port: u16) -> String {
    let mut out = String::from("#!/bin/zsh\n");
    for (name, value) in variables(dir, port) {
        out += &format!("export {name}={}\n", shell_quote(&value));
    }
    out += "clear\nprint 'trmbl is watching what you run in this window.'\nprint 'Close this window to stop.'\nexec zsh -i\n";
    out
}

fn open_terminal(dir: &std::path::Path, port: u16) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("trmbl.command");
    let _ = std::fs::remove_file(&script);
    std::fs::write(&script, terminal_script(&dir.to_string_lossy(), port)).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    run_open(Process::new("/usr/bin/open").arg("-a").arg("Terminal").arg(&script))
}

fn run_open(command: &mut Process) -> Result<(), String> {
    let out = command.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    match out.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

extern "C" {
    fn oh_ask_to_quit(bundle_id: *const std::os::raw::c_char) -> i32;
    fn oh_is_running(bundle_id: *const std::os::raw::c_char) -> i32;
}

fn open_app(dir: &std::path::Path, path: &std::path::Path, bundle_id: &str, port: u16, spki: &str, own_profile: bool) -> Result<(), String> {
    let id = std::ffi::CString::new(bundle_id).map_err(|e| e.to_string())?;
    if !own_profile && unsafe { oh_is_running(id.as_ptr()) } > 0 {
        unsafe { oh_ask_to_quit(id.as_ptr()) };
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while unsafe { oh_is_running(id.as_ptr()) } > 0 {
            if std::time::Instant::now() > until {
                return Err("The app is still open. Quit it, then try again.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    let mut open = Process::new("/usr/bin/open");
    open.arg("-n").arg("-a").arg(path);
    if !own_profile {
        for (name, value) in variables(&dir.to_string_lossy(), port) {
            open.arg("--env").arg(format!("{name}={value}"));
        }
    }
    open.arg("--args")
        .arg(format!("--proxy-server=http://127.0.0.1:{port}"))
        .arg(format!("--ignore-certificate-errors-spki-list={spki}"))
        .arg("--disable-quic");
    if own_profile {
        open.arg(format!("--user-data-dir={}", dir.join("browser").display())).args(["--no-first-run", "--no-default-browser-check"]);
    }
    run_open(&mut open)
}

fn set_trust(dir: &std::path::Path, on: bool) -> Result<(), String> {
    let cert = dir.join("trmbl.pem");
    let run = |args: &[&str]| -> Result<(), String> {
        let out = Process::new("/usr/bin/security").args(args).arg(&cert).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        match out.status.success() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    };
    if on {
        return run(&["add-trusted-cert", "-r", "trustRoot", "-p", "ssl"]);
    }
    run(&["remove-trusted-cert"])?;
    let _ = Process::new("/usr/bin/security").args(["delete-certificate", "-c", AUTHORITY]).stdin(Stdio::null()).output();
    Ok(())
}

pub(crate) fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

const TOOL: &str = "/Library/PrivilegedHelperTools/si.prlabs.trmbl.reader";
const JOB: &str = "/Library/LaunchDaemons/si.prlabs.trmbl.reader.plist";
const LABEL: &str = "si.prlabs.trmbl.reader";

pub fn allowed_already() -> bool {
    std::path::Path::new(TOOL).exists() && std::path::Path::new(JOB).exists()
}

pub fn helper_is_old(socket: &std::path::Path) -> bool {
    std::fs::read_to_string(TOOL).is_ok_and(|held| held != reader_script(&socket.to_string_lossy()))
}

fn reader_script(socket: &str) -> String {
    format!(
        r#"#!/bin/sh
PATH=/usr/bin:/bin:/usr/sbin:/sbin
S={}
N={}
B={}
W=/var/run/si.prlabs.trmbl
trap 'kill $(jobs -p) 2>/dev/null' EXIT TERM
run=""
n=0
last=""
tell=""
dns() {{
  scutil --dns 2>/dev/null | awk '/nameserver\[/ {{ sub(/%.*/, "", $3); print $3 }}' | sort -u > "$W.dns"
  [ -s "$W.dns" ] && pfctl -q -a com.apple/trmbl -t trmbl_dns -T replace -f "$W.dns" 2>/dev/null
  dscacheutil -q host -a name trmbl.prlabs.si | awk '/address:/ {{ print $2 }}' > "$W.keep"
  [ -s "$W.keep" ] && pfctl -q -a com.apple/trmbl -t trmbl_keep -T replace -f "$W.keep" 2>/dev/null
}}
block() {{
  grep -E '^[0-9A-Fa-f:.]+(/[0-9]{{1,3}})?$' "$B" 2>/dev/null | head -n 150000 > "$W.blocks"
  if [ -s "$W.blocks" ]; then
    pfctl -s rules 2>/dev/null | grep -q 'com.apple/\*' || pfctl -q -f /etc/pf.conf 2>/dev/null
    printf '%s\n' 'table <trmbl_block> persist' 'table <trmbl_keep> persist' 'table <trmbl_dns> persist' 'pass out quick proto {{ tcp udp }} to <trmbl_dns> port 53' 'pass out quick to <trmbl_keep>' 'block return out quick to <trmbl_block>' 'block drop in quick from <trmbl_block>' | pfctl -q -a com.apple/trmbl -f - 2>/dev/null
    dns
    pfctl -q -a com.apple/trmbl -t trmbl_block -T replace -f "$W.blocks" 2>/dev/null
    [ -s "$W.token" ] || pfctl -E 2>&1 | sed -n 's/.*Token : //p' > "$W.token"
    head -n 500 "$W.blocks" | while read -r a; do
      case "$a" in *:*) pfctl -q -k ::/0 -k "$a" 2>/dev/null ;; *) pfctl -q -k 0.0.0.0/0 -k "$a" 2>/dev/null ;; esac
    done
  else
    pfctl -q -a com.apple/trmbl -F all 2>/dev/null
    [ -s "$W.token" ] && pfctl -q -X "$(cat "$W.token")" 2>/dev/null
    rm -f "$W.token"
  fi
}}
check() {{
  want=$(($(wc -l < "$W.blocks" 2>/dev/null || echo 0)))
  held=0
  [ "$want" -gt 0 ] || return
  if ! pfctl -s info 2>/dev/null | grep -q '^Status: Enabled'; then
    rm -f "$W.token"
  elif pfctl -s rules 2>/dev/null | grep -q 'com.apple/\*' && pfctl -a com.apple/trmbl -s rules 2>/dev/null | grep -q '^block.*trmbl_block'; then
    held=$(($(pfctl -a com.apple/trmbl -t trmbl_block -T show 2>/dev/null | wc -l)))
  fi
}}
while :; do
  n=$((n + 1))
  now=$(cksum < "$B" 2>/dev/null || echo none)
  if [ "$now" != "$last" ]; then
    last="$now"
    block
    tell=1
  fi
  if [ $((n % 15)) -eq 1 ] || [ -n "$tell" ]; then
    check
    if [ "$held" -lt "$want" ]; then
      block
      check
    elif [ -z "$tell" ] && [ "$want" -gt 0 ]; then
      dns
    fi
    tell=""
    if [ -S "$N" ]; then
      (arp -an; echo ---; ndp -an; echo ---; echo "pf $want $held") 2>/dev/null | nc -U "$N" >/dev/null 2>&1
    fi
  fi
  keep=""
  for e in $run; do
    if kill -0 "${{e#*:}}" 2>/dev/null; then keep="$keep $e"; fi
  done
  run="$keep"
  if [ -S "$S" ]; then
    for i in $(ifconfig -l); do
      case "$i" in
        en[0-9]*|utun[0-9]*|ppp[0-9]*)
          case "$run " in
            *" $i:"*) ;;
            *)
              if ifconfig "$i" | grep -q 'inet '; then
                (tcpdump -i "$i" --direction=out -U -s 1600 -w - 'tcp or udp' 2>/dev/null | nc -U "$S") >/dev/null 2>&1 &
                run="$run $i:$!"
              fi ;;
          esac ;;
      esac
    done
  fi
  sleep 1
done
"#,
        shell_quote(socket),
        shell_quote(&near_of(socket)),
        shell_quote(&blocks_of(socket))
    )
}

pub fn blocks_of(socket: &str) -> String {
    std::path::Path::new(socket).with_file_name("blocks.txt").to_string_lossy().into_owned()
}

pub fn near_of(socket: &str) -> String {
    std::path::Path::new(socket).with_file_name("near.sock").to_string_lossy().into_owned()
}

fn job() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{TOOL}</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ProcessType</key><string>Background</string>
</dict>
</plist>
"#
    )
}

fn install_script(socket: &str) -> String {
    use base64::Engine;
    let pack = |text: String| base64::engine::general_purpose::STANDARD.encode(text);
    let (script, plist) = (pack(reader_script(socket)), pack(job()));
    [
        "set -e".to_string(),
        "/bin/mkdir -p /Library/PrivilegedHelperTools".to_string(),
        format!("/bin/launchctl bootout system/{LABEL} 2>/dev/null || true"),
        format!("for p in $(/usr/bin/pgrep -f '^/bin/sh {TOOL}$'); do /usr/bin/pkill -9 -P $p 2>/dev/null; /bin/kill -9 $p 2>/dev/null; done; true"),
        format!("i=0; while /bin/launchctl print system/{LABEL} >/dev/null 2>&1 && [ $i -lt 40 ]; do /bin/sleep 0.25; i=$((i+1)); done"),
        format!("/bin/rm -f {TOOL} {JOB}"),
        format!("/bin/echo {script} | /usr/bin/base64 -D > {TOOL}"),
        format!("/bin/echo {plist} | /usr/bin/base64 -D > {JOB}"),
        format!("/usr/sbin/chown root:wheel {TOOL} {JOB}"),
        format!("/bin/chmod 755 {TOOL}"),
        format!("/bin/chmod 644 {JOB}"),
        format!("/bin/launchctl bootstrap system {JOB}"),
    ]
    .join("; ")
}

fn remove_script() -> String {
    format!(
        "/bin/launchctl bootout system/{LABEL} 2>/dev/null || true; for p in $(/usr/bin/pgrep -f '^/bin/sh {TOOL}$'); do /usr/bin/pkill -9 -P $p 2>/dev/null; /bin/kill -9 $p 2>/dev/null; done; /bin/rm -f {TOOL} {JOB}; /sbin/pfctl -q -a com.apple/trmbl -F all 2>/dev/null || true; [ -s /var/run/si.prlabs.trmbl.token ] && /sbin/pfctl -q -X $(/bin/cat /var/run/si.prlabs.trmbl.token) 2>/dev/null; /bin/rm -f /var/run/si.prlabs.trmbl.token /var/run/si.prlabs.trmbl.blocks /var/run/si.prlabs.trmbl.dns /var/run/si.prlabs.trmbl.keep; true"
    )
}

pub fn as_admin(script: &str, reason: &str) -> Result<(), String> {
    let literal = script.replace('\\', "\\\\").replace('"', "\\\"");
    let apple = format!("do shell script \"{literal}\" with prompt \"{reason}\" with administrator privileges");
    let out = Process::new("/usr/bin/osascript").args(["-e", &apple]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&out.stderr).to_string();
    if error.contains("-128") {
        return Err("You closed the password prompt, so nothing changed.".into());
    }
    Err(error.trim().to_string())
}

async fn start_reading(dir: PathBuf, me: Arc<RwLock<Me>>, out: flume::Sender<Report>) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let key = KeyPair::generate().map_err(|e| text(&e))?;
    let spki = {
        use base64::Engine;
        use sha2::Digest;
        let der = hudsucker::rcgen::PublicKeyData::subject_public_key_info(&key);
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(&der))
    };
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, AUTHORITY);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let today = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
    let day = |offset: i64| -> Result<_, String> {
        let d = today.checked_add(jiff::Span::new().days(offset)).map_err(|e| text(&e))?;
        Ok(hudsucker::rcgen::date_time_ymd(d.year().into(), d.month() as u8, d.day() as u8))
    };
    params.not_before = day(-1)?;
    params.not_after = day(2)?;
    let cert = params.self_signed(&key).map_err(|e| text(&e))?;
    std::fs::create_dir_all(&dir).map_err(|e| text(&e))?;
    std::fs::write(dir.join("trmbl.pem"), cert.pem()).map_err(|e| text(&e))?;
    let roots = std::fs::read_to_string("/etc/ssl/cert.pem").unwrap_or_default();
    std::fs::write(dir.join("bundle.pem"), format!("{}\n{roots}", cert.pem())).map_err(|e| text(&e))?;
    let issuer = Issuer::new(params, key);
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await.map_err(|e| text(&e))?;
    let port = listener.local_addr().map_err(|e| text(&e))?.port();
    let handler = Reader { me, out: out.clone() };
    let proxy = Proxy::builder()
        .with_listener(listener)
        .with_ca(RcgenAuthority::new(issuer, 1000, aws_lc_rs::default_provider()))
        .with_rustls_connector(aws_lc_rs::default_provider())
        .with_http_handler(handler.clone())
        .with_websocket_handler(handler)
        .build()
        .map_err(|e| text(&e))?;
    let _ = out.send(Report::Reading { port, spki });
    proxy.start().await.map_err(|e| text(&e))
}

#[derive(Clone)]
struct Reader {
    me: Arc<RwLock<Me>>,
    out: flume::Sender<Report>,
}

impl HttpHandler for Reader {
    async fn handle_request(&mut self, ctx: &HttpContext, req: Request<Body>) -> RequestOrResponse {
        let client_port = ctx.client_addr.port();
        let host = req
            .uri()
            .host()
            .map(str::to_string)
            .or_else(|| req.headers().get(header::HOST)?.to_str().ok()?.split(':').next().map(str::to_string))
            .unwrap_or_default()
            .to_lowercase();
        if req.method() == hudsucker::hyper::Method::CONNECT {
            let _ = self.out.send(Report::Opened { client_port, host });
            return req.into();
        }
        let length = req.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
        let streaming = length.is_none() && req.headers().contains_key(header::TRANSFER_ENCODING);
        let upgrade = req.headers().contains_key(header::UPGRADE);
        let (parts, body) = req.into_parts();
        let too_big = length.is_some_and(|n| n > MAX_READ);
        let (body, bytes) = if upgrade || too_big || streaming && is_stream(&parts.headers) {
            (body, None)
        } else {
            read_up_to(body, MAX_READ).await
        };
        let headers: Vec<(String, String)> = parts
            .headers
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).to_string()))
            .collect();
        let target = parts.uri.path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
        let exchange = Exchange { target: &target, headers: &headers, body: bytes.as_deref().unwrap_or(&[]) };
        let found = {
            let me = self.me.read().map(|m| m.clone()).unwrap_or_default();
            inspect::read(&exchange, &me)
        };
        let preview = inspect::preview(&exchange);
        let _ = self.out.send(Report::Request {
            client_port,
            host,
            method: parts.method.to_string(),
            path: target.split('?').next().unwrap_or("").to_string(),
            bytes: bytes.as_ref().map(|b| b.len()).or(length).unwrap_or(0) as u64,
            whole: bytes.is_some(),
            found,
            preview,
        });
        Request::from_parts(parts, body).into()
    }
}

async fn read_up_to(mut body: Body, most: usize) -> (Body, Option<Vec<u8>>) {
    use hudsucker::futures::{stream, StreamExt};
    let mut held: Vec<u8> = vec![];
    while held.len() <= most {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    held.extend_from_slice(&data);
                }
            }
            Some(Err(e)) => return (Body::from_stream(stream::iter([Err::<Vec<u8>, _>(e)])), None),
            None => return (Body::from(held.clone()), Some(held)),
        }
    }
    let rest = http_body_util::BodyStream::new(body)
        .filter_map(|f| async move { f.map(|f| f.into_data().ok().map(|d| d.to_vec())).transpose() });
    (Body::from_stream(stream::iter([Ok(held)]).chain(Box::pin(rest))), None)
}

fn is_stream(headers: &hudsucker::hyper::HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("grpc") || v.contains("event-stream") || v.contains("connect+"))
}

impl WebSocketHandler for Reader {
    async fn handle_message(&mut self, ctx: &WebSocketContext, msg: WsMessage) -> Option<WsMessage> {
        if let WebSocketContext::ClientToServer { src, dst, .. } = ctx {
            let body: &[u8] = match &msg {
                WsMessage::Text(t) => t.as_bytes(),
                WsMessage::Binary(b) => b,
                _ => return Some(msg),
            };
            let me = self.me.read().map(|m| m.clone()).unwrap_or_default();
            let exchange = Exchange { target: dst.path(), headers: &[], body };
            let found = inspect::read(&exchange, &me);
            let preview = inspect::preview(&exchange);
            let _ = self.out.send(Report::Request {
                client_port: src.port(),
                host: dst.host().unwrap_or_default().to_lowercase(),
                method: "Live message".into(),
                path: dst.path().to_string(),
                bytes: body.len() as u64,
                whole: true,
                found,
                preview,
            });
        }
        Some(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    #[tokio::test]
    async fn long_bodies_pass_through_whole_without_being_held() {
        use hudsucker::futures::stream;
        let chunks = || stream::iter((0..10u8).map(|i| Ok::<Vec<u8>, hudsucker::Error>(vec![i; 100])));
        let (body, read) = read_up_to(Body::from_stream(chunks()), 350).await;
        assert!(read.is_none());
        let sent = body.collect().await.unwrap().to_bytes();
        assert_eq!((sent.len(), sent[0], sent[999]), (1000, 0, 9));
        let (body, read) = read_up_to(Body::from_stream(chunks()), 5000).await;
        assert_eq!(read.unwrap().len(), 1000);
        assert_eq!(body.collect().await.unwrap().to_bytes().len(), 1000);
    }

    #[test]
    fn the_terminal_script_points_everything_at_the_reader() {
        let s = terminal_script("/a b", 7000);
        assert!(s.contains("export HTTPS_PROXY='http://127.0.0.1:7000'"));
        assert!(s.contains("export NODE_EXTRA_CA_CERTS='/a b/trmbl.pem'"));
    }

    fn checks(command: &mut Process, text: &str) -> bool {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
        child.wait().unwrap().success()
    }

    #[test]
    fn the_helper_starts_each_network_once_and_picks_up_new_ones() {
        let dir = std::env::temp_dir().join(format!("trmbl-helper-{}", rand::random::<u32>()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let put = |name: &str, text: &str| {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join("bin").join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let at = dir.display().to_string();
        put("ifconfig", &format!("if [ \"$1\" = -l ]; then cat '{at}/list'; else echo ' inet 10.0.0.1'; fi"));
        put("tcpdump", &format!("echo $2 >> '{at}/started'; sleep 30"));
        put("nc", "cat >/dev/null");
        std::fs::write(dir.join("list"), "lo0 en0 awdl0").unwrap();
        let socket = dir.join("s");
        let _held = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let script = reader_script(&socket.to_string_lossy()).replace("PATH=/usr/bin", &format!("PATH={at}/bin:/usr/bin"));
        std::fs::write(dir.join("run"), script).unwrap();
        let mut child = Process::new("/bin/sh").arg(dir.join("run")).process_group(0).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        std::fs::write(dir.join("list"), "lo0 en0 awdl0 en7").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        let _ = child.wait();
        assert_eq!(std::fs::read_to_string(dir.join("started")).unwrap(), "en0\nen7\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_helper_loads_only_addresses_into_the_firewall_and_lets_go_when_the_list_empties() {
        let dir = std::env::temp_dir().join(format!("trmbl-pf-{}", rand::random::<u32>()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let at = dir.display().to_string();
        let put = |name: &str, text: &str| {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join("bin").join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        put("ifconfig", "true");
        put("dscacheutil", "echo 'address: 192.0.2.80'");
        put("scutil", "echo '  nameserver[0] : 192.0.2.53'; echo '  nameserver[1] : fe80::1%en0'");
        put("nc", &format!("cat > '{at}/told'"));
        std::fs::write(dir.join("status"), "Status: Disabled\n").unwrap();
        let _near = std::os::unix::net::UnixListener::bind(dir.join("near.sock")).unwrap();
        put(
            "pfctl",
            &format!(
                "echo \"$*\" >> '{at}/log'; for a; do f=$a; done; case \" $* \" in *' -f - '*) cat >> '{at}/stdin' ;; esac; case \"$*\" in *trmbl_block*-T*replace*) cat \"$f\" >> '{at}/loaded'; cp \"$f\" '{at}/table' ;; *trmbl_dns*replace*) cp \"$f\" '{at}/names' ;; *-T\\ show*) cat '{at}/table' ;; *-s\\ info*) cat '{at}/status' ;; *trmbl*-s\\ rules*) echo 'block return out quick from any to <trmbl_block>' ;; *-s\\ rules*) echo 'anchor \"com.apple/*\" all' ;; *-E*) echo 'Status: Enabled' > '{at}/status'; echo 'Token : 42' ;; esac"
            ),
        );
        let socket = dir.join("names.sock");
        std::fs::write(dir.join("blocks.txt"), "203.0.113.5\nbad; touch pwned\n2001:db8::7\n198.51.100.0/24\n").unwrap();
        let script = reader_script(&socket.to_string_lossy())
            .replace("PATH=/usr/bin", &format!("PATH={at}/bin:/usr/bin"))
            .replace("W=/var/run/si.prlabs.trmbl", &format!("W={at}/run"));
        std::fs::write(dir.join("run.sh"), script).unwrap();
        let mut child = Process::new("/bin/sh").arg(dir.join("run.sh")).current_dir(&dir).process_group(0).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        assert!(std::fs::read_to_string(dir.join("told")).unwrap().ends_with("---\npf 3 3\n"));
        assert_eq!(std::fs::read_to_string(dir.join("names")).unwrap(), "192.0.2.53\nfe80::1\n");
        std::fs::write(dir.join("blocks.txt"), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        let _ = child.wait();
        let log = std::fs::read_to_string(dir.join("log")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("loaded")).unwrap(), "203.0.113.5\n2001:db8::7\n198.51.100.0/24\n");
        assert!(std::fs::read_to_string(dir.join("stdin")).unwrap().contains("block return out quick to <trmbl_block>"));
        for want in ["-a com.apple/trmbl -t trmbl_keep -T replace", "-E", "-k 0.0.0.0/0 -k 203.0.113.5", "-k ::/0 -k 2001:db8::7", "-a com.apple/trmbl -F all", "-X 42"] {
            assert!(log.contains(want), "missing {want} in {log}");
        }
        assert_eq!(log.lines().filter(|l| *l == "-E").count(), 1);
        assert!(!dir.join("pwned").exists() && !log.contains("pwned"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_helper_puts_blocks_back_when_the_firewall_is_turned_off() {
        let dir = std::env::temp_dir().join(format!("trmbl-heal-{}", rand::random::<u32>()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let at = dir.display().to_string();
        let put = |name: &str, text: &str| {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join("bin").join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        for name in ["ifconfig", "dscacheutil", "scutil"] {
            put(name, "true");
        }
        put(
            "pfctl",
            &format!("case \"$*\" in *-E*) echo on >> '{at}/turned'; echo 'Status: Enabled' > '{at}/status'; echo 'Token : 42' ;; *info*) cat '{at}/status' ;; *trmbl*rules*) echo 'block return out quick from any to <trmbl_block>' ;; *rules*) echo 'anchor \"com.apple/*\" all' ;; *show*) echo 203.0.113.5 ;; esac"),
        );
        std::fs::write(dir.join("status"), "Status: Disabled\n").unwrap();
        std::fs::write(dir.join("blocks.txt"), "203.0.113.5\n").unwrap();
        let script = reader_script(&dir.join("names.sock").to_string_lossy())
            .replace("PATH=/usr/bin", &format!("PATH={at}/bin:/usr/bin"))
            .replace("W=/var/run/si.prlabs.trmbl", &format!("W={at}/run"))
            .replace("n % 15", "n % 2");
        std::fs::write(dir.join("run.sh"), script).unwrap();
        let mut child = Process::new("/bin/sh").arg(dir.join("run.sh")).current_dir(&dir).process_group(0).spawn().unwrap();
        let turned_on = |times: usize| {
            (0..100).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                std::fs::read_to_string(dir.join("turned")).is_ok_and(|t| t.lines().count() == times)
            })
        };
        let first = turned_on(1);
        std::thread::sleep(std::time::Duration::from_millis(500));
        std::fs::write(dir.join("status"), "Status: Disabled\n").unwrap();
        let again = turned_on(2);
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        let _ = child.wait();
        assert!(first && again);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_it_installs_is_sound_and_the_path_cannot_break_out() {
        let script = reader_script("/tmp/a b'c $(touch x).sock");
        assert!(script.contains(r"S='/tmp/a b'\''c $(touch x).sock'"));
        assert!(checks(Process::new("/bin/sh").arg("-n"), &script));
        assert!(checks(Process::new("/usr/bin/plutil").args(["-lint", "-s", "-"]), &job()));
        let install = install_script("/tmp/a b'c.sock");
        assert!(!install.contains("a b'c") && !install.contains('"') && !install.contains('\\'));
        assert!(checks(Process::new("/bin/sh").arg("-n"), &install));
        assert!(checks(Process::new("/bin/sh").arg("-n"), &remove_script()));
    }
}
