use crate::engine::Engine;
use crate::notices::Notice;
use crate::risk::Level;
use std::sync::Weak;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tell {
    All,
    Worth,
    Off,
}

impl Tell {
    pub const ALL: [Tell; 3] = [Tell::All, Tell::Worth, Tell::Off];

    pub fn name(self) -> &'static str {
        match self {
            Tell::All => "all",
            Tell::Worth => "worth",
            Tell::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "worth" => Tell::Worth,
            "off" => Tell::Off,
            _ => Tell::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tell::All => "Everything",
            Tell::Worth => "Only what is worth a look",
            Tell::Off => "Nothing",
        }
    }

    pub fn wants(self, level: Level) -> bool {
        match self {
            Tell::All => level <= Level::Note,
            Tell::Worth => level <= Level::Look,
            Tell::Off => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    pub id: String,
    pub title: String,
    pub body: String,
}

pub fn banners(list: &[Notice]) -> Vec<Banner> {
    if list.len() <= 3 {
        return list
            .iter()
            .map(|n| Banner {
                id: n.key.clone(),
                title: match n.level {
                    Level::High => format!("High risk: {}", n.title),
                    _ => n.title.clone(),
                },
                body: n.detail.clone(),
            })
            .collect();
    }
    let high = list.iter().filter(|n| n.level == Level::High).count();
    let named: Vec<&str> = list.iter().take(3).map(|n| n.title.as_str()).collect();
    vec![Banner {
        id: format!("batch:{}", list[0].key),
        title: if high > 0 { format!("{} new things on Worth a look, {high} high risk", list.len()) } else { format!("{} new things on Worth a look", list.len()) },
        body: format!("{}, and {} more.", named.join(". "), list.len() - 3),
    }]
}

extern "C" {
    fn oh_notify_start(callback: extern "C" fn(i32)) -> std::os::raw::c_int;
    fn oh_notify(ident: *const std::os::raw::c_char, title: *const std::os::raw::c_char, body: *const std::os::raw::c_char);
    fn oh_notify_state() -> std::os::raw::c_int;
}

pub fn allowed() -> Option<bool> {
    match unsafe { oh_notify_state() } {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn post(b: &Banner) {
    if let (Ok(i), Ok(t), Ok(x)) = (std::ffi::CString::new(b.id.clone()), std::ffi::CString::new(b.title.clone()), std::ffi::CString::new(b.body.clone())) {
        unsafe { oh_notify(i.as_ptr(), t.as_ptr(), x.as_ptr()) };
    }
}

pub fn start(engine: Weak<Engine>, clicked: extern "C" fn(i32)) {
    if unsafe { oh_notify_start(clicked) } == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        while let Some(e) = engine.upgrade() {
            let waiting = e.take_outbox();
            drop(e);
            for b in banners(&waiting) {
                post(&b);
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::Area;

    fn n(key: &str, level: Level) -> Notice {
        Notice::new(key, Area::Network, level, format!("{key} happened"), format!("about {key}"), "", 1)
    }

    #[test]
    fn the_setting_picks_which_levels_are_sent() {
        assert!(Tell::All.wants(Level::Note) && Tell::All.wants(Level::High) && !Tell::All.wants(Level::Clear));
        assert!(Tell::Worth.wants(Level::Look) && !Tell::Worth.wants(Level::Note));
        assert!(!Tell::Off.wants(Level::High));
        for t in Tell::ALL {
            assert_eq!(Tell::from_name(t.name()), t);
        }
    }

    #[test]
    fn a_few_go_one_by_one_and_a_burst_becomes_one_banner() {
        let few = banners(&[n("a", Level::High), n("b", Level::Note)]);
        assert_eq!(few.len(), 2);
        assert_eq!((few[0].title.as_str(), few[0].body.as_str()), ("High risk: a happened", "about a"));
        let burst = banners(&[n("a", Level::Look), n("b", Level::High), n("c", Level::Note), n("d", Level::Note), n("e", Level::Note)]);
        assert_eq!(burst.len(), 1);
        assert_eq!(burst[0].title, "5 new things on Worth a look, 1 high risk");
        assert_eq!(burst[0].body, "a happened. b happened. c happened, and 2 more.");
    }
}
