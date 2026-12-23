fn main() {
    println!("cargo:rerun-if-env-changed=TRMBL_BUILD");
    println!("cargo:rustc-env=TRMBL_BUILD={}", std::env::var("TRMBL_BUILD").unwrap_or_else(|_| "dev".into()));
    let says = |program: &str, args: &[&str]| {
        std::process::Command::new(program).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads");
    println!("cargo:rustc-env=TRMBL_COMMIT={}", says("git", &["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "not recorded".into()));
    println!("cargo:rustc-env=TRMBL_BUILT={}", says("date", &["+%b %-d, %Y at %-I:%M %p"]).unwrap_or_else(|| "not recorded".into()));
    println!("cargo:rerun-if-changed=assets/logos");
    println!("cargo:rerun-if-changed=native/nstat.m");
    println!("cargo:rerun-if-changed=native/system.m");
    println!("cargo:rerun-if-changed=native/ports.m");
    println!("cargo:rerun-if-changed=native/bar.m");
    println!("cargo:rerun-if-changed=native/wifi.m");
    println!("cargo:rerun-if-changed=native/health.m");
    println!("cargo:rerun-if-changed=native/notify.m");
    println!("cargo:rerun-if-changed=native/login.m");
    println!("cargo:rerun-if-changed=native/vault.swift");
    vault(&says);
    cities();
    cc::Build::new()
        .file("native/nstat.m")
        .file("native/system.m")
        .file("native/ports.m")
        .file("native/bar.m")
        .file("native/wifi.m")
        .file("native/health.m")
        .file("native/notify.m")
        .file("native/login.m")
        .flag("-fobjc-arc")
        .flag("-Wno-deprecated-declarations")
        .compile("trmbl_native");
    if let Some(runtime) = says("xcrun", &["clang", "--print-file-name=libclang_rt.osx.a"]) {
        if let Some(dir) = std::path::Path::new(&runtime).parent().filter(|_| std::path::Path::new(&runtime).exists()) {
            println!("cargo:rustc-link-search=native={}", dir.display());
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=IOKit");
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=CoreMediaIO");
    println!("cargo:rustc-link-lib=framework=SystemConfiguration");
    println!("cargo:rustc-link-lib=framework=CoreWLAN");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    println!("cargo:rustc-link-lib=framework=ServiceManagement");
}

fn vault(says: &dyn Fn(&str, &[&str]) -> Option<String>) {
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    let target = format!("{arch}-apple-macosx13.0");
    let sdk = says("xcrun", &["--sdk", "macosx", "--show-sdk-path"]).expect("macOS SDK");
    let swiftc = says("xcrun", &["--find", "swiftc"]).expect("swiftc");
    let done = std::process::Command::new(&swiftc)
        .args(["-emit-library", "-static", "-parse-as-library", "-O", "-module-name", "TrmblVault", "-target", &target, "-sdk", &sdk])
        .args(["-file-prefix-map", &format!("{}=/trmbl", std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))])
        .args(["native/vault.swift", "-o", &format!("{out}/libtrmbl_vault.a")])
        .status()
        .expect("swiftc");
    assert!(done.success(), "native/vault.swift did not compile");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    if let Some(tools) = std::path::Path::new(&swiftc).parent().and_then(|p| p.parent()) {
        println!("cargo:rustc-link-search=native={}", tools.join("lib/swift/macosx").display());
    }
    println!("cargo:rustc-link-lib=static=trmbl_vault");
    println!("cargo:rustc-link-lib=framework=CryptoKit");
}

fn cities() {
    println!("cargo:rerun-if-changed=data/cities.zst");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("cities.zst");
    let packed = std::fs::read("data/cities.zst").unwrap_or_default();
    if std::fs::read(&out).ok().as_ref() != Some(&packed) {
        std::fs::write(&out, &packed).expect("cities.zst");
    }
}
