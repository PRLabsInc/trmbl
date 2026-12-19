use gpui::{AssetSource, SharedString};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "logos/*.svg"]
#[include = "ports/*.svg"]
#[include = "watch/*.svg"]
#[include = "brand/trmbl-sticker.svg"]
#[include = "brand/sparkles.svg"]
struct Files;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if ["logos/", "ports/", "watch/", "brand/"].iter().any(|d| path.starts_with(d)) {
            return Ok(Files::get(path).map(|f| f.data));
        }
        gpui_component_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        gpui_component_assets::Assets.list(path)
    }
}

const CARRIERS: [&str; 24] = [
    "Airtel", "Vodafone", "Verizon", "T-Mobile", "Hetzner", "OVH", "DigitalOcean", "Linode", "Vultr", "Oracle", "Yandex", "Twilio",
    "Akamai", "Cloudflare", "Microsoft", "Google", "Amazon", "Apple", "Alibaba Cloud", "Fastly", "Netflix", "Dropbox", "Zoom", "Adobe",
];

fn table() -> &'static HashMap<String, (String, bool)> {
    static TABLE: OnceLock<HashMap<String, (String, bool)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let raw: HashMap<String, (String, bool)> = serde_json::from_str(include_str!("../data/logos.json")).expect("logos.json");
        raw.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect()
    })
}

fn path(key: &str, dark: bool) -> Option<SharedString> {
    let (slug, own_dark) = table().get(key)?;
    let tail = if dark && *own_dark { "-dark" } else { "" };
    Some(format!("logos/{slug}{tail}.svg").into())
}

pub fn company(name: &str, dark: bool) -> Option<SharedString> {
    let low = name.to_lowercase();
    if let Some(found) = path(&low, dark) {
        return Some(found);
    }
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != '-').collect();
    CARRIERS
        .iter()
        .find(|c| {
            let c = c.to_lowercase();
            words.contains(&c.as_str()) || (c.contains(' ') && low.contains(&c))
        })
        .and_then(|c| path(&c.to_lowercase(), dark))
}

pub fn server(host: &str, company_name: &str, dark: bool) -> Option<SharedString> {
    let special = [
        ("google-analytics.com", "google analytics"),
        ("googletagmanager.com", "google analytics"),
        ("youtube.com", "youtube"),
        ("googlevideo.com", "youtube"),
        ("whatsapp.net", "whatsapp"),
        ("whatsapp.com", "whatsapp"),
        ("githubcopilot.com", "github copilot"),
        ("claude.ai", "claude"),
        ("generativelanguage.googleapis.com", "gemini"),
    ];
    special
        .iter()
        .find(|(end, _)| host == *end || host.ends_with(&format!(".{end}")))
        .and_then(|(_, key)| path(key, dark))
        .or_else(|| company(company_name, dark))
}

pub fn tool(name: &str, dark: bool) -> Option<SharedString> {
    let base = name.split(" · ").next().unwrap_or(name).to_lowercase();
    let base = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let key = match base {
        "node" | "npx" | "corepack" => "node.js",
        "npm" => "npm",
        "python" | "pip" | "uv" | "poetry" => "python",
        "git" | "git-remote-https" | "git-remote-http" => "git",
        "gh" => "github",
        "cargo" | "rustup" | "rustc" => "rust",
        "go" | "gopls" => "go",
        "brew" => "homebrew",
        "docker" | "com.docker.backend" | "com.docker.vpnkit" => "docker",
        "kubectl" | "helm" => "kubernetes",
        "aws" => "amazon web services",
        "gcloud" => "google cloud",
        "claude" => "claude",
        "cursor-agent" => "cursor",
        "openvpn" | "ovpnagent" | "ovpnhelper" => "openvpn",
        "expressvpnd" => "expressvpn",
        "tailscaled" => "tailscale",
        "java" => "java",
        other => other,
    };
    path(key, dark)
}

pub fn app(bundle_id: Option<&str>, dark: bool) -> Option<SharedString> {
    match bundle_id {
        Some("com.anthropic.claude-code") => path("claude", dark),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_logo_is_in_the_app() {
        for (name, (slug, own_dark)) in table() {
            assert!(Files::get(&format!("logos/{slug}.svg")).is_some(), "{name}");
            assert!(!own_dark || Files::get(&format!("logos/{slug}-dark.svg")).is_some(), "{name}");
        }
    }

    #[test]
    fn finds_the_right_mark() {
        assert_eq!(company("Google", false).unwrap(), "logos/google.svg");
        assert_eq!(company("Bharti Airtel", false).unwrap(), "logos/airtel.svg");
        assert_eq!(company("GitHub", true).unwrap(), "logos/github-dark.svg");
        assert_eq!(server("api.whatsapp.net", "Meta", false).unwrap(), "logos/whatsapp.svg");
        assert_eq!(tool("node · server.js", false).unwrap(), "logos/node-js.svg");
        assert_eq!(tool("python3.11", false).unwrap(), "logos/python.svg");
        assert_eq!(company("Pineapple Networks", false), None);
        assert_eq!(company("10.2.3.4", false), None);
    }
}
