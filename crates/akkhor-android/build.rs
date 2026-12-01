//! Android: pack the dynamic relocations (Android 6+, our minimum is 7) and
//! fold identical functions. Both shrink libakkhor.so without touching code.
//! Set here rather than in .cargo/config.toml, which a RUSTFLAGS variable
//! (as CI uses) would silently override.
//!
//! Also records the commit the library is built from, for `version()`:
//! `GITHUB_SHA` on CI, else `git rev-parse`, else "unknown".

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,--pack-dyn-relocs=android");
        println!("cargo:rustc-cdylib-link-arg=-Wl,--icf=all");
    }
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let commit = std::env::var("GITHUB_SHA").ok().or_else(|| {
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    });
    let commit = commit
        .filter(|c| c.len() >= 7 && c.bytes().all(|b| b.is_ascii_hexdigit()))
        .map_or_else(|| "unknown".to_string(), |c| c[..7].to_string());
    println!("cargo:rustc-env=AKKHOR_COMMIT={commit}");
    // A new commit means a new version string. Ask git where its files
    // are: in a worktree `.git` is a file and HEAD lives elsewhere.
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    if let Some(head) = git(&["rev-parse", "--path-format=absolute", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
        if let Ok(text) = std::fs::read_to_string(&head)
            && let Some(r) = text.strip_prefix("ref: ")
            && let Some(file) = git(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                r.trim(),
            ])
        {
            println!("cargo:rerun-if-changed={file}");
        }
    }
}
