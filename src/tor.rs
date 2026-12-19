use crate::apps::AppInfo;

const PROGRAMS: [&str; 9] = ["tor", "tor.real", "arti", "lyrebird", "obfs4proxy", "snowflake-client", "conjure-client", "meek-client", "webtunnel-client"];
const CHOSEN: [&str; 5] = ["org.torproject.torbrowser", "com.brave.Browser", "org.onionshare.onionshare", "com.mozilla.torbrowser", "im.ricochet.refresh"];

pub fn program(process: &str) -> bool {
    let name = process.to_lowercase();
    PROGRAMS.contains(&name.as_str()) || name.starts_with("tor-") && name.contains("brave")
}

pub fn disguise(process: &str) -> bool {
    program(process) && !["tor", "tor.real", "arti"].contains(&process.to_lowercase().as_str()) && !process.to_lowercase().starts_with("tor-")
}

pub fn chosen(app: Option<&AppInfo>) -> bool {
    app.and_then(|a| a.bundle_id.as_deref()).is_some_and(|id| CHOSEN.contains(&id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_tor_programs_by_name_and_nothing_that_only_sounds_like_one() {
        for yes in ["tor", "Tor", "tor.real", "lyrebird", "snowflake-client", "tor-0.4.8.13-darwin-brave-3"] {
            assert!(program(yes), "{yes}");
        }
        for no in ["torrent", "tor-helper", "mentor", "monitor", "Tor Browser Helper", "storedownloadd"] {
            assert!(!program(no), "{no}");
        }
        assert!(disguise("lyrebird") && !disguise("tor") && !disguise("curl"));
    }
}
