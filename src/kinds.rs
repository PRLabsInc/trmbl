use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Ai,
    Messages,
    Mail,
    Browser,
    Code,
    Sync,
    Social,
    Media,
    Location,
    Analytics,
    Crash,
    Ads,
    Signin,
    Siri,
    Pay,
    Updates,
    Safety,
    Push,
    Dns,
    Time,
    Vpn,
    Vm,
    Remote,
    Web,
    Encrypted,
    Open,
    Nearby,
    Tor,
}

impl Kind {
    pub fn from_id(id: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(id.to_string())).ok()
    }

    pub fn id(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(s)) => s,
            _ => String::new(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Ai => "Prompts and files for AI",
            Kind::Messages => "Messages and calls",
            Kind::Mail => "Email and calendar",
            Kind::Browser => "Web browsing",
            Kind::Code => "Code and developer work",
            Kind::Sync => "Synced and backed-up files",
            Kind::Social => "Social media activity",
            Kind::Media => "What you watch and listen to",
            Kind::Location => "Location, maps and weather",
            Kind::Analytics => "Usage tracking",
            Kind::Crash => "Crash and error reports",
            Kind::Ads => "Ad tracking",
            Kind::Signin => "Sign-in and account",
            Kind::Siri => "Searches and voice requests",
            Kind::Pay => "Payments",
            Kind::Updates => "Update checks",
            Kind::Safety => "Security checks",
            Kind::Push => "Notification link",
            Kind::Dns => "Names of the sites you visit",
            Kind::Time => "Clock check",
            Kind::Vpn => "VPN tunnel",
            Kind::Vm => "Traffic from containers or virtual machines",
            Kind::Remote => "Remote access",
            Kind::Web => "Web requests",
            Kind::Encrypted => "Purpose hidden",
            Kind::Open => "Likely unencrypted data",
            Kind::Nearby => "Looking for devices nearby",
            Kind::Tor => "Tor network",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Kind::Ai => "What you type, plus any files or code the app reads for you, so a model can answer.",
            Kind::Messages => "Chats, calls, attachments, and whether you are online.",
            Kind::Mail => "Emails, calendar events and contacts.",
            Kind::Browser => "Pages you open, what you type into them, and cookies that identify you.",
            Kind::Code => "Source code, package requests and developer account activity.",
            Kind::Sync => "Copies of your files, photos, notes or passwords, kept on the company's servers.",
            Kind::Social => "Posts, views and messages on a social network.",
            Kind::Media => "What you play, pause and search for.",
            Kind::Location => "Where you are or a place you looked up.",
            Kind::Analytics => "What you click and when, tied to an ID for you or this Mac.",
            Kind::Crash => "Error details, which can include file paths and recent activity.",
            Kind::Ads => "An ad ID and the pages or screens you viewed.",
            Kind::Signin => "Account name and sign-in tokens.",
            Kind::Siri => "What you searched for or asked out loud.",
            Kind::Pay => "Card or payment details.",
            Kind::Updates => "Which apps and versions you have.",
            Kind::Safety => "Checks on certificates, apps and links, which reveal what you opened.",
            Kind::Push => "A standing connection that delivers notifications.",
            Kind::Dns => "Every site name this Mac looks up.",
            Kind::Time => "A request for the current time.",
            Kind::Vpn => "Other apps' traffic, wrapped and sent through a VPN. Counted once, under the app it came from.",
            Kind::Vm => "Whatever the software inside the container or virtual machine sends.",
            Kind::Remote => "A remote session, such as SSH.",
            Kind::Web => "A request to a named server. trmbl has not seen the contents.",
            Kind::Encrypted => "Only the size and the address are visible. Turn on site names or read the contents to learn more.",
            Kind::Open => "This connection type normally has no encryption, so anyone on the network path can read it.",
            Kind::Nearby => "Your Mac asking what printers, speakers and other devices are on your network.",
            Kind::Tor => "Wrapped by Tor and sent through a chain of relays. The server shown is only the first one, and nobody watching here can see which sites it reaches.",
        }
    }

    pub fn sensitivity(self) -> Sensitivity {
        match self {
            Kind::Ads | Kind::Analytics | Kind::Crash | Kind::Open => Sensitivity::Watch,
            Kind::Ai
            | Kind::Messages
            | Kind::Mail
            | Kind::Browser
            | Kind::Code
            | Kind::Sync
            | Kind::Social
            | Kind::Location
            | Kind::Siri
            | Kind::Pay
            | Kind::Dns => Sensitivity::Personal,
            _ => Sensitivity::Routine,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    Watch,
    Personal,
    Routine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Seen,
    Program,
    Name,
    Started,
    App,
    Port,
    Address,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wire {
    Unseen,
    Tls,
    OldTls,
    Quic,
    Ssh,
    Plain,
    Other,
    Dns,
    Clock,
    Call,
    Tunnel,
    Finding,
}

impl Wire {
    pub fn id(self) -> &'static str {
        match self {
            Wire::Unseen => "unseen",
            Wire::Tls => "tls",
            Wire::OldTls => "old_tls",
            Wire::Quic => "quic",
            Wire::Ssh => "ssh",
            Wire::Plain => "plain",
            Wire::Other => "other",
            Wire::Dns => "dns",
            Wire::Clock => "clock",
            Wire::Call => "call",
            Wire::Tunnel => "tunnel",
            Wire::Finding => "finding",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "tls" => Wire::Tls,
            "old_tls" => Wire::OldTls,
            "quic" => Wire::Quic,
            "ssh" => Wire::Ssh,
            "plain" => Wire::Plain,
            "other" => Wire::Other,
            "dns" => Wire::Dns,
            "clock" => Wire::Clock,
            "call" => Wire::Call,
            "tunnel" => Wire::Tunnel,
            "finding" => Wire::Finding,
            _ => Wire::Unseen,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Wire::Unseen => "Encryption not checked",
            Wire::Tls => "Encrypted (TLS)",
            Wire::OldTls => "Outdated encryption",
            Wire::Quic => "Encrypted (QUIC)",
            Wire::Ssh => "Encrypted (SSH)",
            Wire::Plain => "Not encrypted",
            Wire::Other => "Not standard HTTPS",
            Wire::Dns => "Name lookups (DNS)",
            Wire::Clock => "Clock check (NTP)",
            Wire::Call => "Call setup (STUN)",
            Wire::Tunnel => "VPN tunnel (WireGuard)",
            Wire::Finding => "Looking for devices nearby",
        }
    }

    pub fn kind(self) -> Option<Kind> {
        Some(match self {
            Wire::Ssh => Kind::Remote,
            Wire::Dns => Kind::Dns,
            Wire::Clock => Kind::Time,
            Wire::Call => Kind::Messages,
            Wire::Tunnel => Kind::Vpn,
            Wire::Finding => Kind::Nearby,
            _ => return None,
        })
    }
}

impl Basis {
    pub fn from_id(id: &str) -> Self {
        match id {
            "seen" => Basis::Seen,
            "program" => Basis::Program,
            "name" => Basis::Name,
            "started" => Basis::Started,
            "app" => Basis::App,
            "port" => Basis::Port,
            _ => Basis::Address,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Basis::Seen => "seen",
            Basis::Program => "program",
            Basis::Name => "name",
            Basis::Started => "started",
            Basis::App => "app",
            Basis::Port => "port",
            Basis::Address => "address",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Basis::Seen => "Seen in its packets",
            Basis::Program => "Known by the program sending it",
            Basis::Name => "Judged by server name",
            Basis::Started => "Judged by how the app was started",
            Basis::App => "Judged by what the app does",
            Basis::Port => "Port number only, not confirmed",
            Basis::Address => "Only the address is known",
        }
    }
}
