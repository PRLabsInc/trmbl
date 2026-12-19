use std::path::Path;

const FILE: &str = "vault";

extern "C" {
    fn oh_vault_ready() -> i32;
    fn oh_vault_wrap(bytes: *const u8, count: isize, out: *mut u8, room: isize) -> i32;
    fn oh_vault_unwrap(bytes: *const u8, count: isize, out: *mut u8, room: isize) -> i32;
}

type Call = unsafe extern "C" fn(*const u8, isize, *mut u8, isize) -> i32;

fn through(call: Call, bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0u8; 4096];
    let n = unsafe { call(bytes.as_ptr(), bytes.len() as isize, out.as_mut_ptr(), out.len() as isize) };
    (n > 0).then(|| {
        out.truncate(n as usize);
        out
    })
}

pub fn ready() -> bool {
    unsafe { oh_vault_ready() != 0 }
}

pub fn exists(dir: &Path) -> bool {
    dir.join(FILE).exists()
}

pub fn open(dir: &Path) -> Option<String> {
    let held = std::fs::read(dir.join(FILE)).ok()?;
    String::from_utf8(through(oh_vault_unwrap, &held)?).ok()
}

pub fn keep(dir: &Path, key: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let held = through(oh_vault_wrap, key.as_bytes()).ok_or_else(|| std::io::Error::other("The security chip did not answer."))?;
    let file = dir.join(FILE);
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(file)?;
    out.write_all(&held)?;
    out.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_comes_back_only_from_its_own_untouched_file() {
        if !ready() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("trmbl-vault-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!exists(&dir) && open(&dir).is_none());
        keep(&dir, "abc123").unwrap();
        assert_eq!(open(&dir).as_deref(), Some("abc123"));
        assert!(keep(&dir, "other").is_err());
        let held = std::fs::read(dir.join(FILE)).unwrap();
        assert!(!held.windows(6).any(|w| w == b"abc123"));
        for at in [0, 10, held.len() - 1] {
            let mut bad = held.clone();
            bad[at] ^= 1;
            std::fs::write(dir.join(FILE), &bad).unwrap();
            assert!(open(&dir).is_none(), "byte {at}");
        }
        std::fs::write(dir.join(FILE), &held[..9]).unwrap();
        assert!(open(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
