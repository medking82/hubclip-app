//! A release must come with the notices of everything in it. This runs on every
//! system, so no package can be built with a list that lacks a dependency.
use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=HUBCLIP_RELEASE");
    if env::var_os("HUBCLIP_RELEASE").is_none() {
        return;
    }
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let read = |name: &str| {
        println!("cargo:rerun-if-changed={}", root.join(name).display());
        fs::read_to_string(root.join(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .replace("\r\n", "\n")
    };
    let notices = read("THIRD-PARTY.txt");
    assert!(read("LICENSE").contains("GNU GENERAL PUBLIC LICENSE"));
    let mut missing = Vec::new();
    for lock in ["Cargo.lock", "linux/Cargo.lock"] {
        for package in read(lock).split("[[package]]").skip(1) {
            let field = |name: &str| {
                package.lines().find_map(|line| {
                    line.strip_prefix(&format!("{name} = \""))?
                        .strip_suffix('"')
                })
            };
            // HubClip's own parts have no source.
            if field("source").is_some() {
                let line = format!("{} {}", field("name").unwrap(), field("version").unwrap());
                if !notices.contains(&format!("\n{line}\n")) {
                    missing.push(line);
                }
            }
        }
    }
    let rustc = std::process::Command::new(env::var_os("RUSTC").unwrap())
        .arg("--version")
        .output()
        .expect("asking rustc for its version");
    let rustc = String::from_utf8(rustc.stdout).unwrap();
    let rust = format!("Rust {}", rustc.split(' ').nth(1).unwrap());
    if !notices.contains(&format!("\n{rust}\n")) {
        missing.push(rust);
    }
    assert!(
        missing.is_empty(),
        "THIRD-PARTY.txt lacks {}; run packaging/notices.py",
        missing.join(", ")
    );
}
