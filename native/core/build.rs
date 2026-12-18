use std::{env, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads");
    let sha = env::var("GITHUB_SHA").ok().or_else(|| {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    let version = env!("CARGO_PKG_VERSION");
    let sha = sha.filter(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit()));
    let name = match &sha {
        Some(hash) => format!("{version}+{}", &hash[..7]),
        None => version.to_owned(),
    };
    println!("cargo:rustc-env=PIXIU_COMMIT={}", sha.unwrap_or_default());
    println!("cargo:rustc-env=PIXIU_VERSION_NAME={name}");
}
