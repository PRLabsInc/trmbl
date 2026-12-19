use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    TrashStartup(String),
    RemoveStartup(String),
    Sharing,
    Network,
    WifiOff,
    Show(String),
}

const STARTUP_DIRS: [&str; 2] = ["/Library/LaunchDaemons", "/Library/LaunchAgents"];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn plain_path(path: &str) -> bool {
    path.starts_with('/') && !path.contains("..") && !path.contains('\'') && !path.contains('\n')
}

fn startup_path(rest: &str) -> Option<String> {
    let end = rest.find(".plist:")? + ".plist".len();
    let raw = &rest[..end];
    let path = match raw.strip_prefix("~/") {
        Some(tail) => home().join(tail).to_string_lossy().to_string(),
        None => raw.to_string(),
    };
    plain_path(&path).then_some(path)
}

fn user_startup(path: &str) -> bool {
    Path::new(path).parent() == Some(home().join("Library/LaunchAgents").as_path())
}

fn system_startup(path: &str) -> bool {
    Path::new(path).parent().is_some_and(|dir| STARTUP_DIRS.iter().any(|d| dir == Path::new(d)))
}

pub fn for_notice(key: &str) -> Option<Fix> {
    if let Some(rest) = key.strip_prefix("mac:startup:") {
        let path = startup_path(rest)?;
        if user_startup(&path) {
            return Some(Fix::TrashStartup(path));
        }
        return system_startup(&path).then_some(Fix::RemoveStartup(path));
    }
    if key.starts_with("mac:remote:") {
        return Some(Fix::Sharing);
    }
    if let Some(app) = key.strip_prefix("mac:online:") {
        return plain_path(app).then(|| Fix::Show(app.to_string()));
    }
    if let Some(rest) = key.strip_prefix("mac:signer:") {
        let path = rest.rsplit_once(':').map(|(p, _)| p)?;
        return plain_path(path).then(|| Fix::Show(path.to_string()));
    }
    if key.starts_with("net:dns:") || key.starts_with("net:proxy:") {
        return Some(Fix::Network);
    }
    if key.starts_with("net:hosts:") {
        return Some(Fix::Show("/etc/hosts".into()));
    }
    if key.starts_with("net:wifi:") || key.starts_with("net:copycat:") || key.starts_with("net:downgrade:") {
        return Some(Fix::WifiOff);
    }
    None
}

impl Fix {
    pub fn label(&self) -> &'static str {
        match self {
            Fix::TrashStartup(_) => "Move it to the Trash",
            Fix::RemoveStartup(_) => "Stop it and move it to the Trash",
            Fix::Sharing => "Open Sharing settings",
            Fix::Network => "Open Network settings",
            Fix::WifiOff => "Turn Wi-Fi off",
            Fix::Show(_) => "Show in Finder",
        }
    }

    pub fn ask(&self) -> Option<String> {
        match self {
            Fix::TrashStartup(path) => Some(format!("trmbl stops it now and moves {path} to your Trash, so it no longer starts with your Mac. You can put it back from the Trash.")),
            Fix::RemoveStartup(path) => Some(format!("trmbl stops it now and moves {path} to your Trash, so it no longer starts with your Mac. macOS asks for your password because this file belongs to the whole Mac. You can put it back from the Trash.")),
            Fix::WifiOff => Some("This Mac leaves the Wi-Fi network right away. Turn Wi-Fi back on from the menu bar when you are somewhere you trust.".into()),
            _ => None,
        }
    }

    pub fn run(&self) -> Result<String, String> {
        match self {
            Fix::TrashStartup(path) => {
                let uid = unsafe { libc::getuid() };
                let _ = quiet("/bin/launchctl", &["bootout", &format!("gui/{uid}"), path]);
                trash(Path::new(path))?;
                Ok("Moved to the Trash. It will not start with your Mac again.".into())
            }
            Fix::RemoveStartup(path) => {
                let uid = unsafe { libc::getuid() };
                let to = crate::relay::shell_quote(&trash_name(Path::new(path)).to_string_lossy());
                let from = crate::relay::shell_quote(path);
                let script = format!(
                    "/bin/launchctl bootout system {from} 2>/dev/null; /bin/launchctl bootout gui/{uid} {from} 2>/dev/null; /bin/mv {from} {to} && /usr/sbin/chown -h {uid} {to}"
                );
                crate::relay::as_admin(&script, "trmbl wants to stop a startup item and move it to your Trash.")?;
                Ok("Moved to the Trash. It will not start with your Mac again.".into())
            }
            Fix::Sharing => open(&["x-apple.systempreferences:com.apple.Sharing-Settings.extension"]).map(|_| String::new()),
            Fix::Network => open(&["x-apple.systempreferences:com.apple.Network-Settings.extension"]).map(|_| String::new()),
            Fix::Show(path) => open(&["-R", path]).map(|_| String::new()),
            Fix::WifiOff => {
                let device = wifi_device().ok_or("This Mac has no Wi-Fi to turn off.")?;
                quiet("/usr/sbin/networksetup", &["-setairportpower", &device, "off"])?;
                Ok("Wi-Fi is off.".into())
            }
        }
    }
}

fn quiet(program: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn open(args: &[&str]) -> Result<(), String> {
    quiet("/usr/bin/open", args)
}

fn trash_name(path: &Path) -> PathBuf {
    let dir = home().join(".Trash");
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut to = dir.join(&name);
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{name} {n}"));
        n += 1;
    }
    to
}

fn trash(path: &Path) -> Result<(), String> {
    let to = trash_name(path);
    std::fs::rename(path, &to).map_err(|e| e.to_string())
}

pub fn wifi_device_in(ports: &str) -> Option<String> {
    let mut lines = ports.lines();
    while let Some(line) = lines.next() {
        if line.trim() == "Hardware Port: Wi-Fi" {
            return lines.next()?.trim().strip_prefix("Device: ").map(str::to_string);
        }
    }
    None
}

fn wifi_device() -> Option<String> {
    let out = Command::new("/usr/sbin/networksetup").arg("-listallhardwareports").output().ok()?;
    wifi_device_in(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_in_a_path_cannot_end_the_quoting() {
        let quoted = crate::relay::shell_quote("/Users/o'brien/.Trash/x; id");
        assert_eq!(quoted, "'/Users/o'\\''brien/.Trash/x; id'");
        let out = Command::new("/bin/sh").args(["-c", &format!("printf %s {quoted}")]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "/Users/o'brien/.Trash/x; id");
    }

    #[test]
    fn each_notice_gets_the_fix_that_matches_it() {
        let me = home().join("Library/LaunchAgents/example.tonelark.plist").to_string_lossy().to_string();
        assert_eq!(for_notice("mac:startup:~/Library/LaunchAgents/example.tonelark.plist:/Applications/T.app/x"), Some(Fix::TrashStartup(me)));
        assert_eq!(for_notice("mac:startup:/Library/LaunchDaemons/example.grab.plist:/tmp/grab"), Some(Fix::RemoveStartup("/Library/LaunchDaemons/example.grab.plist".into())));
        assert_eq!(for_notice("mac:startup:/Library/LaunchDaemons/../x.plist:/tmp/grab"), None);
        assert_eq!(for_notice("mac:startup:/Library/LaunchDaemons/it's.plist:/tmp/grab"), None);
        assert_eq!(for_notice("mac:startup:/System/Library/LaunchDaemons/a.plist:/x"), None);
        assert_eq!(for_notice("mac:remote:Screen Sharing"), Some(Fix::Sharing));
        assert_eq!(for_notice("mac:signer:/Applications/Marl.app:adhoc"), Some(Fix::Show("/Applications/Marl.app".into())));
        assert_eq!(for_notice("mac:online:/Applications/Marl.app/Contents/MacOS/Marl"), Some(Fix::Show("/Applications/Marl.app/Contents/MacOS/Marl".into())));
        assert_eq!(for_notice("net:dns:1.2.3.4"), Some(Fix::Network));
        assert_eq!(for_notice("net:proxy:x"), Some(Fix::Network));
        assert_eq!(for_notice("net:hosts:a"), Some(Fix::Show("/etc/hosts".into())));
        assert_eq!(for_notice("net:copycat:Home:aa"), Some(Fix::WifiOff));
        assert_eq!(for_notice("net:device:aa"), None);
        assert!(Fix::WifiOff.ask().is_some() && Fix::Sharing.ask().is_none());
    }

    #[test]
    fn finds_the_wifi_device() {
        let ports = "Hardware Port: Ethernet\nDevice: en1\nEthernet Address: x\n\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: y\n";
        assert_eq!(wifi_device_in(ports), Some("en0".into()));
        assert_eq!(wifi_device_in("Hardware Port: Ethernet\nDevice: en1\n"), None);
    }

    #[test]
    fn a_user_startup_item_goes_to_the_trash_under_a_free_name() {
        let dir = std::env::temp_dir().join(format!("trmbl-fix-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let to = trash_name(&dir.join("example.plist"));
        assert_eq!(to.parent(), Some(home().join(".Trash").as_path()));
        assert!(!to.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
