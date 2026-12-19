use crate::inspect::Me;

pub fn this_mac() -> Me {
    let (uuid, serial) = device_ids();
    Me {
        computer_names: computer_names(),
        account: std::env::var("USER").unwrap_or_default(),
        home: dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default(),
        device_ids: [uuid, serial].into_iter().filter(|s| !s.is_empty()).collect(),
    }
}

fn device_ids() -> (String, String) {
    extern "C" {
        fn oh_device_ids(uuid: *mut std::os::raw::c_char, ul: usize, serial: *mut std::os::raw::c_char, sl: usize);
    }
    let mut uuid = [0 as std::os::raw::c_char; 128];
    let mut serial = [0 as std::os::raw::c_char; 128];
    unsafe { oh_device_ids(uuid.as_mut_ptr(), 128, serial.as_mut_ptr(), 128) };
    let text = |b: &[std::os::raw::c_char]| unsafe { std::ffi::CStr::from_ptr(b.as_ptr()) }.to_string_lossy().to_string();
    (text(&uuid), text(&serial))
}

fn computer_names() -> Vec<String> {
    let mut buffer = [0u8; 256];
    let ok = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), 255) };
    if ok != 0 {
        return vec![];
    }
    let end = buffer.iter().position(|b| *b == 0).unwrap_or(0);
    let host = String::from_utf8_lossy(&buffer[..end]).to_string();
    let short = host.split('.').next().unwrap_or("").to_string();
    if ["localhost", "mac", "macbook-pro", "macbook-air"].contains(&short.to_lowercase().as_str()) {
        return vec![];
    }
    vec![short]
}
