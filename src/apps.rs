use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::path::{Path, PathBuf};

extern "C" {
    fn oh_bundle_info(path: *const c_char, name: *mut c_char, name_len: usize, id: *mut c_char, id_len: usize) -> c_int;
    fn oh_write_icon(path: *const c_char, out: *const c_char, size: c_int) -> c_int;
    fn oh_signing(path: *const c_char, who: *mut c_char, len: usize) -> c_int;
    fn oh_responsible_pid(pid: c_int) -> c_int;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppClass {
    App,
    Tool,
    System,
}

impl AppClass {
    pub fn id(self) -> &'static str {
        match self {
            AppClass::App => "app",
            AppClass::Tool => "tool",
            AppClass::System => "system",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "app" => AppClass::App,
            "system" => AppClass::System,
            _ => AppClass::Tool,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppClass::App => "App",
            AppClass::Tool => "Command-line tool",
            AppClass::System => "Part of macOS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub class: AppClass,
    pub path: String,
    pub bundle_id: Option<String>,
    pub via: Option<String>,
    pub signer: Signer,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    Apple,
    Team(String),
    AdHoc,
    Unsigned,
    NotChecked,
}

impl Signer {
    pub fn text(&self) -> String {
        match self {
            Signer::Apple => "apple".into(),
            Signer::Team(t) => format!("team {t}"),
            Signer::AdHoc => "adhoc".into(),
            Signer::Unsigned => "unsigned".into(),
            Signer::NotChecked => String::new(),
        }
    }

    pub fn from_text(text: &str) -> Self {
        match text {
            "apple" => Signer::Apple,
            "adhoc" => Signer::AdHoc,
            "unsigned" => Signer::Unsigned,
            "" => Signer::NotChecked,
            t => Signer::Team(t.trim_start_matches("team ").to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Signer::Apple => "Signed by Apple".into(),
            Signer::Team(t) => format!("Signed by {t}"),
            Signer::AdHoc => "Signed, but by no known developer".into(),
            Signer::Unsigned => "Not signed".into(),
            Signer::NotChecked => "Signature not checked".into(),
        }
    }
}

pub fn signer_of(path: &str) -> Signer {
    let Ok(c) = CString::new(path) else { return Signer::NotChecked };
    let mut who = [0 as c_char; 256];
    let kind = unsafe { oh_signing(c.as_ptr(), who.as_mut_ptr(), 256) };
    let who = unsafe { CStr::from_ptr(who.as_ptr()) }.to_string_lossy().to_string();
    match kind {
        1 => Signer::Unsigned,
        2 => Signer::AdHoc,
        3 => Signer::Apple,
        4 => Signer::Team(who),
        _ => Signer::NotChecked,
    }
}

pub struct Resolver {
    signers: HashMap<String, Signer>,
    hints: HashMap<i32, Vec<String>>,
    by_pid: HashMap<(i32, String), AppInfo>,
    icons: PathBuf,
}

impl Resolver {
    pub fn new(icons: PathBuf) -> Self {
        Self { signers: HashMap::new(), hints: HashMap::new(), by_pid: HashMap::new(), icons }
    }

    pub fn forget(&mut self, pid: i32) {
        self.by_pid.retain(|(p, _), _| *p != pid);
        self.hints.remove(&pid);
    }

    pub fn resolve(&mut self, pid: i32, epid: i32, process: &str) -> AppInfo {
        #[cfg(debug_assertions)]
        if let Some(app) = crate::demo::app_of(pid) {
            return app;
        }
        let key = (pid, process.to_string());
        if let Some(app) = self.by_pid.get(&key) {
            return app.clone();
        }
        let path = pid_path(pid);
        let mut app = self.build(pid, epid, process, path.as_deref());
        if !app.path.is_empty() {
            app.signer = self.signers.entry(app.path.clone()).or_insert_with_key(|p| signer_of(p)).clone();
        }
        if path.is_some() {
            self.hints.insert(pid, process_args(pid).map(|a| hosts_in(&a)).unwrap_or_default());
        }
        if path.is_some() {
            if let Some((at, agent)) = crate::agents::find(crate::agents::catalog(), &chain(pid)) {
                if at == 0 {
                    app.agent = Some(agent.id.clone());
                } else if app.class == AppClass::Tool {
                    app.agent = Some(agent.id.clone());
                    app.id = format!("{}@{}", app.id, agent.id);
                    app.via = Some(agent.name.clone());
                }
            }
            self.by_pid.insert(key, app.clone());
        }
        app
    }

    pub fn hints(&self, pid: i32) -> &[String] {
        self.hints.get(&pid).map(Vec::as_slice).unwrap_or(&[])
    }

    fn build(&self, pid: i32, epid: i32, process: &str, path: Option<&Path>) -> AppInfo {
        let Some(path) = path else {
            return AppInfo {
                id: format!("process:{process}"),
                name: process.to_string(),
                class: AppClass::Tool,
                path: String::new(),
                bundle_id: None,
                via: None,
                signer: Signer::NotChecked,
                agent: None,
            };
        };
        let shared = path.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".xpc"));
        if shared && is_web_helper(path) {
            let owner = [epid, responsible(pid)]
                .into_iter()
                .filter(|p| *p > 0 && *p != pid)
                .find_map(pid_path)
                .and_then(|p| owning_app(&p));
            if let Some(app) = owner {
                return self.from_bundle(&app);
            }
        }
        if let Some(app) = owning_app(path).filter(|a| !a.ends_with("Python.app")) {
            return self.from_bundle(&app);
        }
        let path_text = path.to_string_lossy().to_string();
        let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let system = ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/"].iter().any(|p| path_text.starts_with(p));
        let versioned = file.chars().next().is_some_and(|c| c.is_ascii_digit());
        let mut name = if versioned { process.to_string() } else { file };
        let mut id = path_text.clone();
        if let Some(script) = interpreted_script(pid, &name) {
            id = format!("{path_text}#{script}");
            name = script;
        } else if versioned {
            id = format!("tool:{name}");
        }
        let via = if system {
            None
        } else {
            let parent = responsible(pid);
            (parent > 0 && parent != pid)
                .then(|| pid_path(parent))
                .flatten()
                .and_then(|p| owning_app(&p))
                .map(|p| bundle_info(&p).0)
        };
        let class = if system { AppClass::System } else { AppClass::Tool };
        AppInfo { id, name, class, path: path_text, bundle_id: None, via, signer: Signer::NotChecked, agent: None }
    }

    fn from_bundle(&self, app: &Path) -> AppInfo {
        let (name, bundle_id) = bundle_info(app);
        let path = app.to_string_lossy().to_string();
        let id = bundle_id.clone().unwrap_or_else(|| path.clone());
        let system = path.starts_with("/System/Library/");
        let info = AppInfo {
            id,
            name,
            class: if system { AppClass::System } else { AppClass::App },
            path,
            bundle_id,
            via: None,
            signer: Signer::NotChecked,
            agent: None,
        };
        self.write_icon(&info);
        info
    }

    fn write_icon(&self, app: &AppInfo) {
        ensure_icon(&self.icons, &app.path, &app.id);
    }
}

pub fn icon_path(icons: &Path, id: &str) -> PathBuf {
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    icons.join(format!("{safe}.png"))
}

fn is_web_helper(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("com.apple.WebKit") || text.contains("CFNetwork") || text.contains("SafariServices")
}

fn responsible(pid: i32) -> i32 {
    unsafe { oh_responsible_pid(pid) }
}

fn about(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as c_int;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
    (n == size).then_some(info)
}

pub fn running() -> Vec<(i32, u64)> {
    let mut pids = vec![0 as c_int; 8192];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * std::mem::size_of::<c_int>()) as c_int) };
    pids.truncate(n.max(0) as usize);
    let mine = unsafe { libc::getuid() };
    pids.into_iter().filter(|p| *p > 1).filter_map(|p| about(p).filter(|i| i.pbi_uid == mine).map(|i| (p, i.pbi_start_tvsec))).collect()
}

pub fn command(pid: i32) -> Option<Vec<String>> {
    process_args(pid)
}

pub fn ancestors(pid: i32) -> Vec<i32> {
    let mut out = vec![];
    let mut at = pid;
    while out.len() < 12 {
        let up = about(at).map(|i| i.pbi_ppid as i32).unwrap_or(0);
        at = if up > 1 { up } else { responsible(at) };
        if at <= 1 || at == pid || out.contains(&at) {
            break;
        }
        out.push(at);
    }
    out
}

pub fn chain(pid: i32) -> Vec<crate::agents::Step> {
    static BUNDLES: std::sync::Mutex<Option<HashMap<PathBuf, Option<String>>>> = std::sync::Mutex::new(None);
    let mut out = vec![];
    let mut seen = vec![];
    let mut at = pid;
    while at > 1 && out.len() < 12 && !seen.contains(&at) {
        seen.push(at);
        let Some(path) = pid_path(at) else { break };
        let bundle = owning_app(&path).and_then(|app| {
            let mut known = BUNDLES.lock().ok()?;
            known.get_or_insert_with(HashMap::new).entry(app.clone()).or_insert_with(|| bundle_info(&app).1).clone()
        });
        let script = path.file_name().and_then(|n| script_path(at, &n.to_string_lossy()));
        out.push(crate::agents::Step { path: path.to_string_lossy().to_string(), bundle, script });
        let up = about(at).map(|i| i.pbi_ppid as i32).unwrap_or(0);
        at = if up > 1 { up } else { responsible(at) };
    }
    out
}

pub fn pid_path(pid: i32) -> Option<PathBuf> {
    let mut buffer = vec![0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buffer[..n as usize]).to_string()))
}

fn owning_app(path: &Path) -> Option<PathBuf> {
    inner_agent_app(crate::agents::catalog(), path).or_else(|| outer_app(path))
}

fn inner_agent_app(list: &[crate::agents::Agent], path: &Path) -> Option<PathBuf> {
    let text = path.to_string_lossy();
    list.iter()
        .flat_map(|a| a.paths.iter())
        .filter(|mark| mark.ends_with(".app/"))
        .filter_map(|mark| text.find(mark.as_str()).map(|at| (at, at + mark.len() - 1)))
        .filter(|(at, _)| text[..*at].contains(".app/") || text[..*at].ends_with(".app"))
        .min()
        .map(|(_, end)| PathBuf::from(&text[..end]))
}

fn outer_app(path: &Path) -> Option<PathBuf> {
    let mut found = PathBuf::new();
    for part in path.components() {
        found.push(part);
        if part.as_os_str().to_string_lossy().ends_with(".app") {
            return Some(found);
        }
    }
    None
}

fn bundle_info(app: &Path) -> (String, Option<String>) {
    let fallback = app.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let Ok(path) = CString::new(app.to_string_lossy().as_bytes()) else {
        return (fallback, None);
    };
    let mut name = [0 as c_char; 256];
    let mut id = [0 as c_char; 256];
    let ok = unsafe { oh_bundle_info(path.as_ptr(), name.as_mut_ptr(), 256, id.as_mut_ptr(), 256) };
    if ok == 0 {
        return (fallback, None);
    }
    let name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().to_string();
    let id = unsafe { CStr::from_ptr(id.as_ptr()) }.to_string_lossy().to_string();
    let name = match crate::agents::catalog().iter().find(|a| a.bundles.contains(&id)) {
        Some(agent) => agent.name.clone(),
        None if name.is_empty() => fallback,
        None => name,
    };
    (name, (!id.is_empty()).then_some(id))
}

fn interpreter(name: &str) -> Option<&str> {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    ["node", "python", "Python", "ruby", "perl", "deno", "bun", "java"].contains(&base).then_some(base)
}

fn script_path(pid: i32, name: &str) -> Option<String> {
    interpreter(name)?;
    first_script(&process_args(pid)?)
}

fn first_script(args: &[String]) -> Option<String> {
    let mut rest = args.iter().skip(1);
    loop {
        let arg = rest.next()?;
        match arg.as_str() {
            "-e" | "-c" | "-p" | "-E" | "--eval" | "--print" | "-" | "-m" => return None,
            a if a.starts_with('-') => continue,
            _ => return Some(arg.clone()),
        }
    }
}

fn interpreted_script(pid: i32, name: &str) -> Option<String> {
    let base = interpreter(name)?;
    let args = process_args(pid)?;
    Some(format!("{base} · {}", script_label(&args[1.min(args.len())..])?))
}

fn script_label(args: &[String]) -> Option<String> {
    let mut rest = args.iter();
    let script = loop {
        let arg = rest.next()?;
        match arg.as_str() {
            "-e" | "-c" | "-p" | "-E" | "--eval" | "--print" | "-" => return Some("inline script".into()),
            "-m" => return rest.next().filter(|m| tidy(m)).cloned(),
            "-jar" => continue,
            a if a.starts_with('-') => continue,
            _ => break arg,
        }
    };
    let path = Path::new(script);
    let stem = path.file_name()?.to_string_lossy().to_string();
    if !tidy(&stem) {
        return None;
    }
    let generic = ["index.js", "main.js", "cli.js", "main.py", "__main__.py", "server.js", "index.mjs"];
    if !generic.contains(&stem.as_str()) {
        return Some(stem);
    }
    let parent = path
        .parent()?
        .components()
        .rev()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .find(|p| !["dist", "bin", "lib", "src", "build"].contains(&p.as_str()) && tidy(p))?;
    Some(format!("{parent}/{stem}"))
}

fn tidy(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c))
}

fn hosts_in(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for arg in args {
        for part in arg.split(['=', ',', ' ', '"', '\'']) {
            let Some((scheme, _)) = part.split_once("://") else { continue };
            if !["http", "https", "ws", "wss", "grpc", "grpcs"].contains(&scheme) {
                continue;
            }
            let host = url::Url::parse(&part.replacen("grpc", "http", 1)).ok().and_then(|u| u.host_str().map(str::to_lowercase));
            if let Some(h) = host.filter(|h| h.contains('.') && h.parse::<std::net::IpAddr>().is_err() && !out.contains(h)) {
                out.push(h);
            }
        }
    }
    out.truncate(12);
    out
}

pub fn can_watch(path: &str) -> bool {
    #[cfg(debug_assertions)]
    if crate::demo::on() {
        return crate::demo::opens(path);
    }
    let Ok(entries) = std::fs::read_dir(Path::new(path).join("Contents/Frameworks")) else { return false };
    entries.filter_map(Result::ok).any(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        name.ends_with(" Framework.framework") && (e.path().join("Helpers").exists() || name == "Electron Framework.framework")
    })
}

pub fn ensure_icon(icons: &Path, path: &str, id: &str) {
    let out = icon_path(icons, id);
    if out.exists() {
        return;
    }
    if let (Ok(from), Ok(to)) = (CString::new(path), CString::new(out.to_string_lossy().as_bytes())) {
        unsafe { oh_write_icon(from.as_ptr(), to.as_ptr(), 128) };
    }
}

fn process_args(pid: i32) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: usize = 0;
    let probe = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
    if probe != 0 || size < 4 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    let read = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    if read != 0 || size < 4 {
        return None;
    }
    buffer.truncate(size);
    let argc = i32::from_ne_bytes(buffer[..4].try_into().ok()?).max(0) as usize;
    let rest = &buffer[4..];
    let exec_end = rest.iter().position(|b| *b == 0)?;
    let args_start = exec_end + rest[exec_end..].iter().position(|b| *b != 0)?;
    Some(
        rest[args_start..]
            .split(|b| *b == 0)
            .take(argc)
            .map(|a| String::from_utf8_lossy(a).to_string())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_app_inside_another_app_is_its_own_app() {
        let list: Vec<crate::agents::Agent> = serde_json::from_str(
            r#"[{"id":"handrail","name":"Handrail","company":"Northmodel","works":"operate","paths":["/Handrail.app/"],"operates":true},
                {"id":"chatloom","name":"Chatloom","company":"Northmodel","works":"chat","paths":["/Chatloom.app/"]}]"#,
        )
        .unwrap();
        let inner = Path::new("/Applications/Chatloom.app/Contents/Resources/Handrail.app/Contents/SharedSupport/HandrailHelper.app/Contents/MacOS/HandrailHelper");
        assert_eq!(inner_agent_app(&list, inner), Some(PathBuf::from("/Applications/Chatloom.app/Contents/Resources/Handrail.app")));
        let outer = Path::new("/Applications/Chatloom.app/Contents/MacOS/Chatloom");
        assert_eq!(inner_agent_app(&list, outer), None);
        assert_eq!(outer_app(outer), Some(PathBuf::from("/Applications/Chatloom.app")));
        let alone = Path::new("/Applications/Handrail.app/Contents/MacOS/Handrail");
        assert_eq!(inner_agent_app(&list, alone), None);
        assert_eq!(outer_app(alone), Some(PathBuf::from("/Applications/Handrail.app")));
        let other = Path::new("/Applications/Chatloom.app/Contents/Frameworks/Updater.app/Contents/MacOS/Updater");
        assert_eq!(inner_agent_app(&list, other), None);
    }

    fn label(args: &[&str]) -> Option<String> {
        script_label(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn reads_server_names_from_how_a_program_was_started() {
        let args = ["x", "--api=https://api.sample.test/v1?key=abc", "--up", "wss://live.sample.test", "http://127.0.0.1:9", "file:///a"];
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        assert_eq!(hosts_in(&args), vec!["api.sample.test", "live.sample.test"]);
    }

    #[test]
    fn scripts_are_named_without_keeping_what_was_typed() {
        assert_eq!(label(&["/opt/x/server/dist/index.js"]).unwrap(), "server/index.js");
        assert_eq!(label(&["--inspect", "/a/tool.py", "--key=abc"]).unwrap(), "tool.py");
        assert_eq!(label(&["-m", "http.server"]).unwrap(), "http.server");
        assert_eq!(label(&["-e", "fetch('https://x?key=abc')"]).unwrap(), "inline script");
        assert_eq!(label(&["a b?key=abc"]), None);
    }
}
