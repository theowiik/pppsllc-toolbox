//! Puts the commit this build was made from into the program (`format::SavedWith`).
//! Releases and the Nix package pass it in `PPPSLLC_COMMIT`; a build in a checkout asks git,
//! which adds `-dirty` when there are changes that aren't committed.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    println!("cargo:rerun-if-env-changed=PPPSLLC_COMMIT");
    for path in ["build.rs", "Cargo.toml", "src", "assets", "../common/src"] {
        println!("cargo:rerun-if-changed={path}");
    }
    // Written on every commit and checkout.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"])
        && Path::new(&log).exists()
    {
        println!("cargo:rerun-if-changed={log}");
    }
    let commit = std::env::var("PPPSLLC_COMMIT")
        .ok()
        .filter(|c| !c.is_empty())
        .or_else(|| {
            git(&[
                "describe",
                "--always",
                "--dirty",
                "--abbrev=40",
                "--exclude=*",
            ])
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=KUBRICK_COMMIT={commit}");
}
