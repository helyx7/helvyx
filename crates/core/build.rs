// sqlx::migrate! embeds the files at compile time; without this, an incremental
// build misses a newly added migration.
//
// The running version is the git description of the build (tag, or commit when
// there is no tag, "-dirty" when the tree has changes). Without git: "unknown".
use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    println!("cargo:rerun-if-changed=migrations-pg");
    // Asked from git, because .git is a file in a worktree. Cargo runs this again at every build when a file it
    // watches is missing. The reflog of HEAD moves with each commit and each branch taken here.
    for name in ["HEAD", "logs/HEAD", "refs/tags", "packed-refs"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let version =
        git(&["describe", "--tags", "--always", "--dirty"]).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=HELVYX_BUILD_VERSION={version}");
}
