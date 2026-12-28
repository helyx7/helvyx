//! A config.toml that cannot be read, and the real binary: no command prints or logs what the file holds.
use std::fs;
use std::process::{Command, Stdio};

/// Invented. In the file it stands where a token would.
const MARKER: &str = "zq7INVENTED";

/// Every command that reads config.toml. A new command goes here too.
const COMMANDS: &[&[&str]] = &[
    &["serve", "--port", "0"],
    &["doctor"],
    &["doctor", "--json"],
    &["connect"],
    &["sync"],
    &["sync", "--source", "1", "--quiet"],
    &["user", "add", "someone", "--password-stdin"],
    &["user", "passwd", "someone", "--password-stdin"],
    &["user", "list"],
    &["source", "add-local", "Notes", "/nowhere"],
    &[
        "source",
        "add-ics",
        "Agenda",
        "https://example.invalid/a.ics",
    ],
    &["source", "list"],
    &["source", "remove", "1"],
    &["source", "kinds"],
    &["notify", "test"],
    &["notify", "digest"],
    &["notify", "send", "title", "body"],
    &["notify", "history"],
    &["agent", "token"],
    &["agent", "revoke"],
];

#[test]
fn no_command_shows_the_content_of_a_faulty_config() {
    let dir = std::env::temp_dir().join(format!("helvyx-faulty-config-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let conf = dir.join("config.toml");
    for (text, line) in [
        // A quote is missing: the TOML error quotes the line.
        (format!("[calendar]\ntoken = \"{MARKER}\n"), 2),
        // The wrong kind of value: the message of the TOML error holds the value.
        (
            format!("[notifications]\ndesktop = true\ntasks_enabled = \"{MARKER}\"\n"),
            3,
        ),
    ] {
        fs::write(&conf, &text).unwrap();
        for args in COMMANDS {
            // The log goes to the output of the process. No database answers at this address: a command that
            // went past the faulty file would fail there, and the check of the line below would say it.
            let out = Command::new(env!("CARGO_BIN_EXE_helvyx"))
                .args(*args)
                .env_clear()
                .env("HOME", &dir)
                .env("HELVYX_CONFIG", &conf)
                .env("HELVYX_DATA_DIR", dir.join("data"))
                .env("HELVYX_SECRETS_DIR", dir.join("secrets"))
                .env("HELVYX_DATABASE_URL", "postgres://nobody@127.0.0.1:1/none")
                .env("RUST_LOG", "trace")
                .env("RUST_BACKTRACE", "1")
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let said = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(!said.contains(MARKER), "{args:?} shows the token: {said}");
            assert!(!out.status.success(), "{args:?} accepts the file: {said}");
            assert!(
                said.contains(&format!("config.toml: line {line} ")),
                "{args:?}: {said}"
            );
        }
        assert_eq!(fs::read_to_string(&conf).unwrap(), text, "file changed");
    }
    fs::remove_dir_all(&dir).unwrap();
}
