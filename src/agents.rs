use crate::apps::AppInfo;
use crate::store::{Amount, Bucket};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Works {
    Code,
    Chat,
    Local,
    Operate,
}

impl Works {
    pub fn label(self) -> &'static str {
        match self {
            Works::Code => "Writes and runs code",
            Works::Chat => "Chat app",
            Works::Local => "Runs models on this Mac",
            Works::Operate => "Sees the screen, clicks and types for you",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub company: String,
    pub works: Works,
    #[serde(default)]
    pub bundles: Vec<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub operates: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    pub path: String,
    pub bundle: Option<String>,
    pub script: Option<String>,
}

impl Step {
    fn file(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    fn label(&self) -> String {
        let script = self.script.as_deref().and_then(|s| s.rsplit('/').next()).filter(|s| !s.is_empty());
        match script {
            Some(script) => format!("{} · {script}", self.file()),
            None => self.file().to_string(),
        }
    }
}

impl Agent {
    pub fn is(&self, step: &Step) -> bool {
        let within = |text: &str| self.paths.iter().any(|p| text.contains(p.as_str()));
        let named = |file: &str| self.names.iter().any(|n| n == file);
        step.bundle.as_ref().is_some_and(|b| self.bundles.contains(b))
            || named(step.file())
            || within(&step.path)
            || step.script.as_deref().is_some_and(|s| within(s) || named(s.rsplit('/').next().unwrap_or_default()))
    }
}

pub fn catalog() -> &'static [Agent] {
    static LIST: OnceLock<Vec<Agent>> = OnceLock::new();
    LIST.get_or_init(|| {
        #[cfg(debug_assertions)]
        if crate::demo::on() {
            return crate::demo::agents();
        }
        serde_json::from_str(include_str!("../data/agents.json")).expect("agents.json")
    })
}

pub fn named(id: &str) -> Option<&'static Agent> {
    catalog().iter().find(|a| a.id == id)
}

pub fn find<'a>(list: &'a [Agent], chain: &[Step]) -> Option<(usize, &'a Agent)> {
    chain.iter().enumerate().find_map(|(at, step)| list.iter().find(|a| a.is(step)).map(|a| (at, a)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    Started,
    Program,
}

impl Access {
    pub const ALL: [Access; 2] = [Access::Started, Access::Program];

    pub fn id(self) -> &'static str {
        match self {
            Access::Started => "started",
            Access::Program => "program",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Seen {
    pub agent: String,
    pub access: Access,
    pub what: String,
}

pub fn judge(list: &[Agent], chain: &[Step]) -> Option<Seen> {
    let (at, agent) = find(list, chain)?;
    if at > 0 {
        return Some(Seen { agent: agent.id.clone(), access: Access::Program, what: chain[0].label() });
    }
    let part_of_it = chain[1..].iter().any(|s| agent.is(s));
    (!part_of_it).then(|| Seen { agent: agent.id.clone(), access: Access::Started, what: agent.name.clone() })
}

#[derive(Debug, Clone, Default)]
pub struct Tally {
    pub agent: String,
    pub connections: i64,
    pub sent: i64,
    pub received: i64,
    pub starts: i64,
    pub programs: i64,
    pub servers: BTreeSet<String>,
    pub started: BTreeMap<String, i64>,
    pub companies: BTreeMap<String, Amount>,
    pub apps: BTreeMap<String, Amount>,
}

impl Tally {
    pub fn accesses(&self) -> i64 {
        self.connections + self.programs + self.starts
    }
}

fn slot<'a>(by: &'a mut HashMap<String, Tally>, agent: &str) -> &'a mut Tally {
    by.entry(agent.to_string()).or_insert_with(|| Tally { agent: agent.to_string(), ..Default::default() })
}

pub fn tally<'a>(traffic: impl Iterator<Item = &'a (Bucket, Amount)>, apps: &HashMap<String, AppInfo>, counts: &[(i64, Seen, i64)], from_hour: i64) -> Vec<Tally> {
    let mut by: HashMap<String, Tally> = HashMap::new();
    for (b, a) in traffic {
        let Some(agent) = apps.get(&b.app).and_then(|i| i.agent.as_deref()) else { continue };
        let t = slot(&mut by, agent);
        t.connections += a.connections;
        t.sent += a.sent;
        t.received += a.received;
        t.servers.insert(b.server().to_string());
        *t.companies.entry(b.company.clone()).or_default() += *a;
        *t.apps.entry(b.app.clone()).or_default() += *a;
    }
    for (_, seen, times) in counts.iter().filter(|c| c.0 >= from_hour) {
        let t = slot(&mut by, &seen.agent);
        match seen.access {
            Access::Started => t.starts += times,
            Access::Program => {
                t.programs += times;
                *t.started.entry(seen.what.clone()).or_default() += times;
            }
        }
    }
    let mut out: Vec<Tally> = by.into_values().collect();
    out.sort_by(|a, b| b.accesses().cmp(&a.accesses()).then(a.agent.cmp(&b.agent)));
    out
}

#[derive(Debug, Clone, Default)]
pub struct Rollup {
    pub company: String,
    pub agents: Vec<Tally>,
    pub connections: i64,
    pub programs: i64,
    pub starts: i64,
    pub sent: i64,
    pub servers: BTreeSet<String>,
}

impl Rollup {
    pub fn accesses(&self) -> i64 {
        self.connections + self.programs + self.starts
    }
}

pub fn company_of<'a>(list: &'a [Agent], agent: &'a str) -> &'a str {
    list.iter().find(|a| a.id == agent).map(|a| a.company.as_str()).unwrap_or(agent)
}

pub fn by_company(rows: Vec<Tally>, list: &[Agent]) -> Vec<Rollup> {
    let mut out: Vec<Rollup> = vec![];
    for t in rows {
        let company = company_of(list, &t.agent).to_string();
        let at = match out.iter().position(|r| r.company == company) {
            Some(at) => at,
            None => {
                out.push(Rollup { company, ..Default::default() });
                out.len() - 1
            }
        };
        let r = &mut out[at];
        r.connections += t.connections;
        r.programs += t.programs;
        r.starts += t.starts;
        r.sent += t.sent;
        r.servers.extend(t.servers.iter().cloned());
        r.agents.push(t);
    }
    out.sort_by(|a, b| b.accesses().cmp(&a.accesses()).then(a.company.cmp(&b.company)));
    out
}

pub fn hourly(connections: &[(i64, String, i64)], apps: &HashMap<String, AppInfo>, counts: &[(i64, Seen, i64)], start: i64, hours: usize) -> HashMap<String, Vec<f64>> {
    let mut out: HashMap<String, Vec<f64>> = HashMap::new();
    let mut add = |agent: &str, hour: i64, n: i64| {
        if hour >= start && ((hour - start) as usize) < hours {
            out.entry(agent.to_string()).or_insert_with(|| vec![0.0; hours])[(hour - start) as usize] += n as f64;
        }
    };
    for (hour, app, n) in connections {
        if let Some(agent) = apps.get(app).and_then(|a| a.agent.as_deref()) {
            add(agent, *hour, *n);
        }
    }
    for (hour, seen, n) in counts {
        add(&seen.agent, *hour, *n);
    }
    out
}

pub fn gaps(spans: &[(i64, i64)], since: i64, until: i64) -> Vec<(i64, i64)> {
    spans.windows(2).map(|w| (w[0].1.max(since), w[1].0.min(until))).filter(|(from, to)| to - from > 60).collect()
}

#[derive(Default)]
pub struct Watch {
    known: HashMap<i32, u64>,
    primed: bool,
}

impl Watch {
    pub fn look(&mut self, running: &[(i32, u64)]) -> Look {
        let new: Vec<i32> = running.iter().filter(|(pid, start)| self.known.get(pid) != Some(start)).map(|(pid, _)| *pid).collect();
        self.known = running.iter().copied().collect();
        Look { new, first: !std::mem::replace(&mut self.primed, true) }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Look {
    pub new: Vec<i32>,
    pub first: bool,
}

#[derive(Default)]
pub struct Active {
    own: HashMap<i32, String>,
}

impl Active {
    pub fn note(&mut self, pid: i32, seen: Option<&Seen>) {
        match seen.filter(|s| s.access == Access::Started) {
            Some(s) => self.own.insert(pid, s.agent.clone()),
            None => self.own.remove(&pid),
        };
    }

    pub fn now(&mut self, running: &[(i32, u64)]) -> Vec<String> {
        self.own.retain(|pid, _| running.iter().any(|(p, _)| p == pid));
        let ids: BTreeSet<String> = self.own.values().cloned().collect();
        ids.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Agent> {
        serde_json::from_str(
            r#"[{"id":"pairloom","name":"Pairloom","company":"Northmodel","works":"code","paths":["/pairloom-cli/"],"names":["pairloom"]},
                {"id":"codewren","name":"Codewren","company":"Lanternworks","works":"code","bundles":["example.codewren"]}]"#,
        )
        .unwrap()
    }

    fn step(path: &str) -> Step {
        Step { path: path.into(), ..Default::default() }
    }

    #[test]
    fn an_agent_started_by_another_agent_is_counted_as_itself() {
        let list: Vec<Agent> = serde_json::from_str(
            r#"[{"id":"handrail","name":"Handrail","company":"Northmodel","works":"operate","paths":["/Handrail.app/"],"operates":true},
                {"id":"chatloom","name":"Chatloom","company":"Northmodel","works":"chat","paths":["/Chatloom.app/"]}]"#,
        )
        .unwrap();
        let inner = step("/Applications/Chatloom.app/Contents/Resources/Handrail.app/Contents/MacOS/Handrail");
        let outer = step("/Applications/Chatloom.app/Contents/MacOS/Chatloom");
        assert_eq!(judge(&list, &[inner.clone(), outer.clone()]), Some(Seen { agent: "handrail".into(), access: Access::Started, what: "Handrail".into() }));
        let helper = step("/Applications/Chatloom.app/Contents/Resources/Handrail.app/Contents/SharedSupport/HandrailHelper.app/Contents/MacOS/HandrailHelper");
        assert_eq!(judge(&list, &[helper, inner, outer.clone()]), None);
        assert_eq!(judge(&list, &[outer]).map(|s| s.agent), Some("chatloom".into()));
    }

    #[test]
    fn the_real_list_reads_and_every_agent_can_be_matched() {
        let all: Vec<Agent> = serde_json::from_str(include_str!("../data/agents.json")).unwrap();
        assert!(all.len() >= 10);
        assert!(all.iter().all(|a| !a.bundles.is_empty() || !a.paths.is_empty() || !a.names.is_empty()));
        let mut ids: Vec<&str> = all.iter().map(|a| a.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        let order = |id: &str| all.iter().position(|a| a.id == id).unwrap();
        assert!(order("skydive") < order("chatgpt"));
    }

    #[test]
    fn a_program_is_tied_to_the_nearest_agent_above_it() {
        let list = list();
        let chain = [step("/usr/bin/curl"), step("/bin/zsh"), step("/opt/tools/bin/pairloom"), step("/Applications/Termlet.app/Contents/MacOS/Termlet")];
        assert_eq!(judge(&list, &chain), Some(Seen { agent: "pairloom".into(), access: Access::Program, what: "curl".into() }));
        assert_eq!(find(&list, &chain).map(|(at, a)| (at, a.id.as_str())), Some((2, "pairloom")));
    }

    #[test]
    fn a_script_run_by_an_interpreter_is_matched_by_its_script_path() {
        let list = list();
        let node = Step { path: "/opt/tools/bin/node".into(), bundle: None, script: Some("/opt/tools/lib/pairloom-cli/cli.js".into()) };
        assert_eq!(judge(&list, &[node.clone()]), Some(Seen { agent: "pairloom".into(), access: Access::Started, what: "Pairloom".into() }));
        let child = Step { path: "/opt/tools/bin/node".into(), bundle: None, script: Some("/work/build.js".into()) };
        assert_eq!(judge(&list, &[child, node]).unwrap().what, "node · build.js");
    }

    #[test]
    fn a_file_that_only_mentions_an_agent_is_not_the_agent() {
        let list = list();
        assert_eq!(judge(&list, &[step("/bin/cat"), step("/bin/zsh")]), None);
        let reader = Step { path: "/usr/bin/less".into(), bundle: None, script: None };
        assert_eq!(judge(&list, &[reader]), None);
        let real: Vec<Agent> = serde_json::from_str(include_str!("../data/agents.json")).unwrap();
        for path in ["/usr/bin/git", "/bin/zsh", "/usr/bin/curl", "/Applications/Marlnote.app/Contents/MacOS/Marlnote", "/opt/tools/bin/node"] {
            assert!(real.iter().all(|a| !a.is(&step(path))), "{path}");
        }
        let named = Step { path: "/opt/tools/bin/python3".into(), bundle: None, script: Some("/opt/tools/bin/aider".into()) };
        assert_eq!(find(&real, &[named]).map(|(_, a)| a.id.as_str()), Some("aider"));
        let versioned = step("/opt/tools/share/claude/versions/9.9.9");
        assert_eq!(find(&real, &[versioned]).map(|(_, a)| a.id.as_str()), Some("claude-code"));
    }

    #[test]
    fn an_agents_own_helper_is_not_a_new_start() {
        let list = list();
        let app = Step { path: "/Applications/Codewren.app/Contents/MacOS/Codewren".into(), bundle: Some("example.codewren".into()), script: None };
        let helper = Step { path: "/Applications/Codewren.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper".into(), bundle: Some("example.codewren".into()), script: None };
        assert_eq!(judge(&list, &[app.clone()]).unwrap().access, Access::Started);
        assert_eq!(judge(&list, &[helper, app]), None);
    }

    #[test]
    fn a_program_no_agent_started_is_left_alone() {
        assert_eq!(judge(&list(), &[step("/usr/bin/curl"), step("/bin/zsh"), step("/Applications/Termlet.app/Contents/MacOS/Termlet")]), None);
        assert_eq!(judge(&list(), &[]), None);
    }

    #[test]
    fn only_programs_that_appear_after_the_first_look_are_new() {
        let mut watch = Watch::default();
        assert_eq!(watch.look(&[(10, 100), (11, 100)]), Look { new: vec![10, 11], first: true });
        assert_eq!(watch.look(&[(10, 100), (11, 100), (12, 105)]), Look { new: vec![12], first: false });
        assert!(watch.look(&[(10, 100), (12, 105)]).new.is_empty());
        assert_eq!(watch.look(&[(10, 100), (11, 230)]).new, vec![11]);
    }

    #[test]
    fn an_agent_is_running_until_its_own_program_ends() {
        let mut active = Active::default();
        active.note(10, Some(&seen("pairloom", Access::Started, "Pairloom")));
        active.note(11, Some(&seen("pairloom", Access::Program, "git")));
        active.note(12, Some(&seen("codewren", Access::Started, "Codewren")));
        active.note(13, None);
        assert_eq!(active.now(&[(10, 1), (11, 1), (12, 1), (13, 1)]), ["codewren", "pairloom"]);
        assert_eq!(active.now(&[(11, 1), (12, 1)]), ["codewren"]);
        active.note(12, None);
        assert!(active.now(&[(11, 1), (12, 9)]).is_empty());
    }

    #[test]
    fn agents_of_one_company_add_up_and_share_their_servers() {
        let list: Vec<Agent> = serde_json::from_str(
            r#"[{"id":"pairloom","name":"Pairloom","company":"Northmodel","works":"code","names":["pairloom"]},
                {"id":"glidepath","name":"Glidepath","company":"Northmodel","works":"chat","names":["glidepath"],"operates":true},
                {"id":"codewren","name":"Codewren","company":"Lanternworks","works":"code","names":["codewren"]}]"#,
        )
        .unwrap();
        assert!(list[1].operates && !list[0].operates);
        let row = |agent: &str, connections: i64, programs: i64, servers: &[&str]| Tally { agent: agent.into(), connections, programs, servers: servers.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let rows = vec![row("codewren", 30, 0, &["a.example"]), row("pairloom", 20, 5, &["api.example", "b.example"]), row("glidepath", 8, 0, &["api.example"]), row("stray", 1, 0, &[])];
        let groups = by_company(rows, &list);
        assert_eq!(groups.iter().map(|g| (g.company.as_str(), g.accesses(), g.agents.len())).collect::<Vec<_>>(), [("Northmodel", 33, 2), ("Lanternworks", 30, 1), ("stray", 1, 1)]);
        assert_eq!(groups[0].servers.len(), 2);
        assert_eq!((groups[0].connections, groups[0].programs), (28, 5));
    }

    fn app(id: &str, agent: Option<&str>) -> (String, AppInfo) {
        let info = AppInfo {
            id: id.into(),
            name: id.into(),
            class: crate::apps::AppClass::Tool,
            path: id.into(),
            bundle_id: None,
            via: None,
            signer: crate::apps::Signer::NotChecked,
            agent: agent.map(Into::into),
        };
        (id.into(), info)
    }

    fn sent(hour: i64, app: &str, company: &str, host: &str, connections: i64) -> (Bucket, Amount) {
        let bucket = Bucket {
            hour,
            app: app.into(),
            process: app.into(),
            company: company.into(),
            host: host.into(),
            likely: String::new(),
            address: "203.0.113.9".into(),
            port: 443,
            udp: false,
            kind: crate::kinds::Kind::Web,
            basis: crate::kinds::Basis::Name,
            wire: crate::kinds::Wire::Tls,
            lan: false,
        };
        (bucket, Amount { sent: 100 * connections, received: 10 * connections, connections })
    }

    fn seen(agent: &str, access: Access, what: &str) -> Seen {
        Seen { agent: agent.into(), access, what: what.into() }
    }

    #[test]
    fn every_access_is_added_up_per_agent() {
        let apps: HashMap<String, AppInfo> = [app("pairloom", Some("pairloom")), app("/usr/bin/curl@pairloom", Some("pairloom")), app("marlnote", None)].into();
        let traffic = [
            sent(10, "pairloom", "Northmodel", "api.northmodel.example", 7),
            sent(11, "/usr/bin/curl@pairloom", "Dropmitten", "in.dropmitten.example", 2),
            sent(11, "marlnote", "Marlnote", "sync.marlnote.example", 50),
        ];
        let counts = [(9, seen("pairloom", Access::Program, "git"), 40), (10, seen("pairloom", Access::Program, "git"), 3), (10, seen("pairloom", Access::Started, "Pairloom"), 1), (11, seen("codewren", Access::Program, "rg"), 2)];
        let rows = tally(traffic.iter(), &apps, &counts, 10);
        assert_eq!(rows.iter().map(|t| t.agent.as_str()).collect::<Vec<_>>(), ["pairloom", "codewren"]);
        let t = &rows[0];
        assert_eq!((t.connections, t.programs, t.starts, t.sent, t.received), (9, 3, 1, 900, 90));
        assert_eq!(t.accesses(), 13);
        assert_eq!(t.servers.len(), 2);
        assert_eq!(t.started.get("git"), Some(&3));
        assert_eq!(t.companies.get("Northmodel").map(|a| a.connections), Some(7));
        assert_eq!(t.apps.len(), 2);
        assert_eq!(rows[1].programs, 2);
    }

    #[test]
    fn each_hour_gets_its_own_point_and_other_hours_are_left_out() {
        let apps: HashMap<String, AppInfo> = [app("pairloom", Some("pairloom")), app("marlnote", None)].into();
        let connections = [(10, "pairloom".to_string(), 7), (12, "pairloom".to_string(), 1), (11, "marlnote".to_string(), 50), (2, "pairloom".to_string(), 99)];
        let counts = [(10, seen("pairloom", Access::Program, "git"), 3), (13, seen("pairloom", Access::Program, "git"), 5)];
        let lines = hourly(&connections, &apps, &counts, 10, 3);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines["pairloom"], vec![10.0, 0.0, 1.0]);
    }

    #[test]
    fn time_trmbl_was_not_running_shows_as_a_gap() {
        let spans = [(1_000, 5_000), (5_030, 9_000), (12_000, 20_000)];
        assert_eq!(gaps(&spans, 0, 20_000), vec![(9_000, 12_000)]);
        assert_eq!(gaps(&spans, 10_000, 20_000), vec![(10_000, 12_000)]);
        assert!(gaps(&spans, 12_000, 20_000).is_empty());
        assert!(gaps(&spans[..1], 0, 20_000).is_empty());
    }

    #[test]
    fn access_ids_round_trip() {
        for a in Access::ALL {
            assert_eq!(Access::from_id(a.id()), Some(a));
        }
        assert_eq!(Access::from_id("nothing"), None);
    }
}
