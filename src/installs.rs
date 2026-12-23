use crate::store::Amount;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub names: Vec<String>,
    pub verbs: Vec<String>,
    pub registries: Vec<String>,
    #[serde(default)]
    pub mains: Vec<String>,
}

pub fn catalog() -> &'static [Tool] {
    static LIST: std::sync::OnceLock<Vec<Tool>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        #[cfg(debug_assertions)]
        if crate::demo::on() {
            return crate::demo::installers();
        }
        serde_json::from_str(include_str!("../data/installers.json")).expect("installers.json")
    })
}

pub fn named(id: &str) -> Option<&'static Tool> {
    catalog().iter().find(|t| t.id == id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub tool: String,
    pub verb: String,
}

const CARRIERS: [&str; 11] = ["node", "python", "Python", "ruby", "bash", "sh", "zsh", "env", "perl", "php", "tclsh"];

fn base(arg: &str) -> String {
    let file = arg.rsplit('/').next().unwrap_or(arg);
    let stem = ["js", "cjs", "mjs", "py", "rb", "sh", "phar"].iter().find_map(|e| file.strip_suffix(e).and_then(|f| f.strip_suffix('.'))).unwrap_or(file);
    let cut = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    if cut.is_empty() { stem.to_string() } else { cut.to_string() }
}

pub fn read(list: &[Tool], args: &[String]) -> Read {
    let retitled: Vec<String> = match args.first() {
        Some(first) if first.contains(' ') && !first.starts_with('/') => first.split_whitespace().map(str::to_string).chain(args.iter().skip(1).cloned()).collect(),
        _ => args.to_vec(),
    };
    let mut words = retitled.iter();
    let Some(first) = words.next() else { return Read::No };
    let mut program = base(first);
    if program == "java" {
        let launched = retitled.iter().enumerate().find_map(|(at, w)| list.iter().find(|t| t.mains.contains(w)).map(|t| (at, t)));
        let Some((at, tool)) = launched else { return Read::No };
        return match retitled[at + 1..].iter().find(|w| !w.starts_with('-') && !w.is_empty()) {
            Some(v) if tool.verbs.contains(v) => Read::Install(Command { tool: tool.id.clone(), verb: v.clone() }),
            Some(_) => Read::No,
            None => Read::Unsettled,
        };
    }
    let mut hops = 0;
    while CARRIERS.contains(&program.as_str()) && hops < 3 {
        hops += 1;
        program = loop {
            let Some(word) = words.next() else { return Read::No };
            if word == "-m" {
                match words.next() {
                    Some(module) => break base(module),
                    None => return Read::No,
                }
            }
            if !word.starts_with('-') && !word.contains('=') {
                break base(word);
            }
        };
    }
    let verb = words.find(|w| !w.starts_with('-') && !w.is_empty());
    let tool = list.iter().find(|t| t.names.contains(&program));
    match (tool, verb) {
        (Some(t), Some(v)) if t.verbs.contains(v) => Read::Install(Command { tool: t.id.clone(), verb: v.clone() }),
        (Some(_), None) => Read::Unsettled,
        _ => Read::No,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Install(Command),
    Unsettled,
    No,
}

pub const LOOKS: u8 = 5;

#[derive(Default)]
pub struct Unsettled {
    waiting: Vec<(i32, u64, u8)>,
}

impl Unsettled {
    pub fn add(&mut self, pid: i32, start: u64) {
        self.waiting.push((pid, start, 0));
    }

    pub fn again(&mut self, running: &[(i32, u64)]) -> Vec<i32> {
        self.waiting.retain_mut(|(pid, start, looks)| {
            *looks += 1;
            *looks <= LOOKS && running.iter().any(|(p, s)| p == pid && s == start)
        });
        self.waiting.iter().map(|w| w.0).collect()
    }

    pub fn settle(&mut self, pid: i32) {
        self.waiting.retain(|w| w.0 != pid);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Registry,
    Outside,
    Unnamed,
}

pub fn place(tool: Option<&Tool>, server: &str) -> Place {
    let hosts = crate::blocks::lookups(server);
    if hosts.is_empty() {
        return Place::Unnamed;
    }
    let home = |h: &String| tool.is_some_and(|t| t.registries.iter().any(|r| h == r || h.strip_suffix(r.as_str()).is_some_and(|x| x.ends_with('.'))));
    if hosts.iter().any(home) { Place::Registry } else { Place::Outside }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub server: String,
    pub company: String,
    pub amount: Amount,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub id: i64,
    pub tool: String,
    pub verb: String,
    pub started: i64,
    pub ended: i64,
    pub agent: Option<String>,
    pub sends: Vec<Sent>,
}

impl Install {
    pub fn at(&self, tool: Option<&Tool>, place_wanted: Place) -> Vec<&Sent> {
        self.sends.iter().filter(|s| place(tool, &s.server) == place_wanted).collect()
    }
}

pub const LOST: i64 = -1;

#[derive(Default)]
pub struct Running {
    roots: HashMap<i32, (u64, i64)>,
    members: HashMap<i32, i64>,
}

impl Running {
    pub fn member(&self, ancestors: &[i32]) -> Option<i64> {
        ancestors.iter().find_map(|p| self.roots.get(p).map(|r| r.1))
    }

    pub fn begin(&mut self, pid: i32, start: u64, id: i64) {
        self.roots.insert(pid, (start, id));
        self.members.insert(pid, id);
    }

    pub fn join(&mut self, pid: i32, id: i64) {
        self.members.insert(pid, id);
    }

    pub fn ended(&mut self, running: &[(i32, u64)]) -> Vec<i64> {
        let alive = |pid: &i32, start: &u64| running.iter().any(|(p, s)| p == pid && s == start);
        let mut done: Vec<i64> = self.roots.iter().filter(|(pid, (start, _))| !alive(pid, start)).map(|(_, (_, id))| *id).collect();
        done.sort_unstable();
        self.roots.retain(|pid, (start, _)| alive(pid, start));
        let live: Vec<i64> = self.roots.values().map(|r| r.1).collect();
        self.members.retain(|pid, id| live.contains(id) && running.iter().any(|(p, _)| p == pid));
        done
    }

    pub fn ids(&self) -> Vec<i64> {
        self.roots.values().map(|r| r.1).collect()
    }

    pub fn members(&self) -> &HashMap<i32, i64> {
        &self.members
    }
}

pub fn roots(found: &[(i32, Vec<i32>, Command)]) -> Vec<&(i32, Vec<i32>, Command)> {
    found.iter().filter(|(_, above, _)| !above.iter().any(|a| found.iter().any(|(p, _, _)| p == a))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Tool> {
        serde_json::from_str(
            r#"[{"id":"packhouse","name":"Packhouse","names":["packhouse","packhouse-cli"],"verbs":["install","add"],"registries":["registry.packhouse.example"]},
                {"id":"wheelyard","name":"Wheelyard","names":["wheelyard"],"verbs":["install"],"registries":["pkgs.wheelyard.example"]}]"#,
        )
        .unwrap()
    }

    fn cmd(words: &[&str]) -> Option<(String, String)> {
        match read(&list(), &words.iter().map(|w| w.to_string()).collect::<Vec<_>>()) {
            Read::Install(c) => Some((c.tool, c.verb)),
            _ => None,
        }
    }

    #[test]
    fn reads_the_tool_and_what_it_was_asked_to_do_and_nothing_else() {
        let found = Some(("packhouse".to_string(), "install".to_string()));
        assert_eq!(cmd(&["packhouse", "install", "--token=abc", "https://user:secret@registry.packhouse.example/x"]), found);
        assert_eq!(cmd(&["/opt/bin/node22", "--no-warnings", "/opt/lib/packhouse-cli.js", "install"]), found);
        assert_eq!(cmd(&["env", "KEY=1", "node", "/opt/lib/packhouse-cli.js", "--quiet", "install"]), found);
        assert_eq!(cmd(&["python3.12", "-m", "wheelyard", "install", "x"]), Some(("wheelyard".into(), "install".into())));
        assert_eq!(cmd(&["packhouse", "add", "leftpadder"]), Some(("packhouse".into(), "add".into())));
        assert_eq!(cmd(&["packhouse install      "]), found);
    }

    #[test]
    fn reads_tools_run_by_other_interpreters_and_by_java() {
        let list: Vec<Tool> = serde_json::from_str(
            r#"[{"id":"jarloft","name":"Jarloft","names":["jarloft"],"mains":["example.jarloft.Launcher"],"verbs":["install","package"],"registries":["repo.jarloft.example"]},
                {"id":"tunesmith","name":"Tunesmith","names":["tunesmith"],"verbs":["require"],"registries":["repo.tunesmith.example"]}]"#,
        )
        .unwrap();
        let got = |words: &[&str]| read(&list, &words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        let jarloft = |verb: &str| Read::Install(Command { tool: "jarloft".into(), verb: verb.into() });
        assert_eq!(got(&["/opt/jdk/bin/java", "-classpath", "/opt/jarloft/boot/launcher.jar", "-Dhome=/opt/jarloft", "example.jarloft.Launcher", "-q", "package"]), jarloft("package"));
        assert_eq!(got(&["java", "example.jarloft.Launcher"]), Read::Unsettled);
        assert_eq!(got(&["java", "example.jarloft.Launcher", "clean"]), Read::No);
        assert_eq!(got(&["java", "-jar", "/opt/other/server.jar", "install"]), Read::No);
        assert_eq!(got(&["php8.3", "/opt/bin/tunesmith.phar", "require", "x/y"]), Read::Install(Command { tool: "tunesmith".into(), verb: "require".into() }));
        assert_eq!(got(&["/opt/libexec/tclsh8.6", "/opt/bin/tunesmith", "require"]), Read::Install(Command { tool: "tunesmith".into(), verb: "require".into() }));
    }

    #[test]
    fn other_commands_are_not_installs() {
        assert_eq!(cmd(&["packhouse", "run", "install"]), None);
        assert_eq!(cmd(&["packhouse"]), None);
        assert_eq!(cmd(&["node", "server.js", "install"]), None);
        assert_eq!(cmd(&["wheelyard", "add"]), None);
        assert_eq!(cmd(&[]), None);
    }

    #[test]
    fn a_tool_that_has_not_named_its_command_yet_is_looked_at_again() {
        let words = |w: &[&str]| w.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(read(&list(), &words(&["packhouse", "", ""])), Read::Unsettled);
        assert_eq!(read(&list(), &words(&["packhouse"])), Read::Unsettled);
        assert_eq!(read(&list(), &words(&["packhouse", "run"])), Read::No);
        let mut u = Unsettled::default();
        u.add(10, 100);
        u.add(11, 100);
        assert_eq!(u.again(&[(10, 100), (11, 100)]), [10, 11]);
        u.settle(10);
        assert_eq!(u.again(&[(11, 100)]), [11]);
        assert!(u.again(&[(11, 200)]).is_empty());
        u.add(12, 100);
        for _ in 0..LOOKS {
            assert_eq!(u.again(&[(12, 100)]), [12]);
        }
        assert!(u.again(&[(12, 100)]).is_empty());
    }

    #[test]
    fn a_server_is_the_registry_outside_it_or_has_no_name() {
        let tools = list();
        let tool = tools.first();
        assert_eq!(place(tool, "registry.packhouse.example"), Place::Registry);
        assert_eq!(place(tool, "cdn.registry.packhouse.example"), Place::Registry);
        assert_eq!(place(tool, "notregistry.packhouse.example"), Place::Outside);
        assert_eq!(place(tool, "hooks.chatterbox.example"), Place::Outside);
        assert_eq!(place(tool, "203.0.113.9"), Place::Unnamed);
        assert_eq!(place(None, "registry.packhouse.example"), Place::Outside);
    }

    #[test]
    fn programs_under_an_install_belong_to_it_until_it_ends() {
        let mut r = Running::default();
        r.begin(10, 100, 7);
        assert_eq!(r.member(&[40, 10, 2]), Some(7));
        assert_eq!(r.member(&[40, 2]), None);
        r.join(11, 7);
        assert!(r.ended(&[(10, 100), (11, 101)]).is_empty());
        assert_eq!(r.members().len(), 2);
        assert_eq!(r.ended(&[(10, 250), (11, 101)]), vec![7]);
        assert!(r.members().is_empty() && r.ids().is_empty());
    }

    #[test]
    fn an_install_started_by_another_install_is_part_of_the_first() {
        let c = Command { tool: "packhouse".into(), verb: "install".into() };
        let found = vec![(20, vec![10, 1], c.clone()), (21, vec![20, 10, 1], c.clone()), (30, vec![1], c)];
        assert_eq!(roots(&found).iter().map(|f| f.0).collect::<Vec<_>>(), [20, 30]);
    }
}
