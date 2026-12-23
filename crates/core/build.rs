// sqlx::migrate! embeds the files at compile time; without this, an incremental
// build misses a newly added migration.
//
// The running version is the git description of the build (tag, or commit when
// there is no tag, "-dirty" when the tree has changes). Without git: "inconnue".
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=migrations-pg");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs");
    let version = Command::new("git")
        .args(["describe", "--tags", "--always", "--dirty"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "inconnue".into());
    println!("cargo:rustc-env=HELVYX_BUILD_VERSION={version}");
}
