//! `helvyx token` as a program, in a temporary folder. PATH holds only stubs: the systemd of this
//! machine is never called. Every run also checks that no token is shown or handed over.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

const CAL: &str = "cal-INVENTED-7f3a";
const NTFY: &str = "tk_INVENTED9b2c";

struct Hub(PathBuf);

impl Drop for Hub {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Hub {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let hub =
            Self(std::env::temp_dir().join(format!("helvyx-token-{}-{n}", std::process::id())));
        fs::create_dir_all(hub.0.join("bin")).unwrap();
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub.sh");
        for name in ["systemctl", "runuser", "getent"] {
            symlink(&stub, hub.0.join("bin").join(name)).unwrap();
        }
        hub.put("show", "");
        hub
    }

    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn get(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    fn mode(&self, name: &str) -> u32 {
        let meta = fs::metadata(self.0.join(name)).unwrap();
        meta.permissions().mode() & 0o7777
    }

    fn owner(&self, name: &str) -> (u32, u32) {
        let meta = fs::symlink_metadata(self.0.join(name)).unwrap();
        (meta.uid(), meta.gid())
    }

    fn restarted(&self) -> bool {
        self.get("calls")
            .lines()
            .any(|l| l == "systemctl restart helvyx")
    }

    /// Exit code and everything printed.
    fn run_in(&self, lang: &str, args: &str, input: &str) -> (i32, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_helvyx"))
            .arg("token")
            .args(args.split_whitespace())
            .env_clear()
            .env("PATH", self.0.join("bin"))
            .env("STUB_DIR", &self.0)
            .env("HELVYX_CONFIG", self.0.join("config.toml"))
            .env("HELVYX_LANG", lang)
            .env("RUST_LOG", "trace")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that reads nothing may already be gone.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        let shown = [out.stdout, out.stderr].concat();
        let shown = String::from_utf8(shown).unwrap();
        for value in [CAL, NTFY, "INVENTED"] {
            assert!(!shown.contains(value), "{args}: shown: {shown}");
            assert!(!self.get("calls").contains(value), "{args}: handed over");
        }
        (out.status.code().unwrap(), shown)
    }

    fn run(&self, args: &str) -> (i32, String) {
        self.run_in("en", args, "")
    }

    /// `init` ends well, says nothing and writes nothing.
    fn init_writes_nothing(&self, why: &str) {
        let before = self.get("secrets/calendar.env");
        assert_eq!(
            self.run("calendar init"),
            (0, String::new()),
            "in doubt: {why}"
        );
        assert_eq!(self.get("secrets/calendar.env"), before, "{why}");
        assert!(!self.0.join("secrets/.calendar.env.new").exists(), "{why}");
    }
}

fn calendar_env(value: &str) -> String {
    format!("HELVYX_CALENDAR_TOKEN={value}\n")
}

fn is_new_token(text: &str) -> bool {
    text.strip_prefix("HELVYX_CALENDAR_TOKEN=")
        .and_then(|t| t.strip_suffix('\n'))
        .is_some_and(|t| t.len() == 48 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[test]
fn status_says_where_the_tokens_are() {
    let hub = Hub::new();
    let at = |name: &str| hub.0.join(name).display().to_string();
    let (cal, ntfy, conf) = (
        at("secrets/calendar.env"),
        at("secrets/ntfy.env"),
        at("config.toml"),
    );
    assert_eq!(
        hub.run("calendar status"),
        (0, format!("no file {cal}\nnothing in config.toml\n"))
    );
    assert_eq!(hub.run("ntfy status"), (0, "no token\n".into()));
    hub.put("secrets/calendar.env", &calendar_env(CAL));
    hub.put("secrets/ntfy.env", &format!("HELVYX_NTFY_TOKEN='{NTFY}'\n"));
    assert_eq!(
        hub.run("calendar status"),
        (0, format!("token in {cal}\nnothing in config.toml\n"))
    );
    assert_eq!(
        hub.run_in("fr", "ntfy status", ""),
        (0, format!("jeton présent ({ntfy})\n"))
    );
    hub.put(
        "config.toml",
        &format!("lang = 'fr'\n[calendar]\ntoken = '{CAL}'\n"),
    );
    // Without HELVYX_LANG the language is the one of config.toml.
    assert_eq!(
        hub.run_in("", "calendar status", ""),
        (
            0,
            format!(
                "jeton dans {cal}\nATTENTION : un jeton est encore dans {conf} (lance : helvyx token calendar migrate)\n"
            )
        )
    );
    // The token of the calendar is not the one of ntfy.
    assert_eq!(
        hub.run("ntfy status"),
        (0, format!("token present ({ntfy})\n"))
    );
    assert!(!hub.0.join("calls").exists(), "status calls nothing");
}

#[test]
fn init_gives_a_new_installation_its_token_once() {
    let hub = Hub::new();
    let (code, shown) = hub.run("calendar init");
    assert_eq!(code, 0, "{shown}");
    assert!(shown.starts_with("ICS token written to "), "{shown}");
    let written = hub.get("secrets/calendar.env");
    assert!(is_new_token(&written));
    assert!(!shown.contains(written.trim().split_once('=').unwrap().1));
    assert_eq!(hub.mode("secrets/calendar.env"), 0o640);
    assert_eq!(hub.mode("secrets"), 0o750);
    assert!(!hub.0.join("config.toml").exists(), "config.toml created");
    assert!(!hub.restarted());
    hub.init_writes_nothing("second run");

    // A comment, the usual folders in the unit and settings without a token are no doubt.
    let hub = Hub::new();
    hub.put("config.toml", "# [calendar]\nport = 8787\n");
    hub.put("other.env", "RUST_LOG=debug\n# HELVYX_CONFIG=/x\n");
    let dir = hub.0.display();
    hub.put(
        "show",
        &format!(
            "Environment=HELVYX_CONFIG={dir}/config.toml HELVYX_SECRETS_DIR={dir}/secrets HELVYX_CALENDAR_TOKEN= A=1\n\
             EnvironmentFiles={dir}/absent.env (ignore_errors=yes)\nEnvironmentFiles={dir}/other.env (ignore_errors=no)\n"
        ),
    );
    hub.run("calendar init");
    assert!(is_new_token(&hub.get("secrets/calendar.env")));
}

#[test]
fn init_in_doubt_writes_nothing() {
    for config in [
        "[calendar]\ntoken = 'x'\n",
        "calendar.token = \"x\"\n",
        "[Calendar]\ntoken = \"x\"\n",
        "[calendar]\ntimezone = \"UTC\"\n",
        "\"cal\\u0065ndar\" = { token = \"x\" }\n",
        "port = \n",
    ] {
        let hub = Hub::new();
        hub.put("config.toml", config);
        hub.init_writes_nothing(config);
    }
    for (file, text) in [
        ("secrets/calendar.env", "# to fill in\n".to_string()),
        ("secrets/ntfy.env", calendar_env(CAL)),
        ("secrets/old/calendar.env.bak", calendar_env(CAL)),
    ] {
        let hub = Hub::new();
        hub.put(file, &text);
        hub.init_writes_nothing(file);
    }
    let hub = Hub::new();
    fs::write(hub.0.join("config.toml"), b"port = 1 # \xff\n").unwrap();
    hub.init_writes_nothing("config.toml is not text");
    let hub = Hub::new();
    fs::create_dir(hub.0.join("config.toml")).unwrap();
    hub.init_writes_nothing("config.toml is a folder");
    let hub = Hub::new();
    symlink("absent", hub.0.join("config.toml")).unwrap();
    hub.init_writes_nothing("config.toml is a link to nothing");
    let hub = Hub::new();
    fs::create_dir(hub.0.join("secrets")).unwrap();
    symlink("absent", hub.0.join("secrets/calendar.env")).unwrap();
    hub.init_writes_nothing("calendar.env is a link to nothing");

    // systemd.
    let hub = Hub::new();
    hub.put("broken", "");
    hub.init_writes_nothing("systemctl fails");
    let hub = Hub::new();
    fs::remove_file(hub.0.join("bin/systemctl")).unwrap();
    hub.init_writes_nothing("no systemctl");
    for show in [
        format!("Environment=RUST_LOG=info HELVYX_CALENDAR_TOKEN={CAL}"),
        format!("Environment=A=1 \"HELVYX_CALENDAR_TOKEN={CAL}\""),
        "Environment=HELVYX_CONFIG=/elsewhere/config.toml".into(),
        "Environment=A=1 \"HELVYX_SECRETS_DIR=/else where\"".into(),
        "EnvironmentFiles=@/drop.env (ignore_errors=no)".into(),
        "EnvironmentFiles=@/moved.env (ignore_errors=yes)".into(),
        "EnvironmentFiles=@/*.conf (ignore_errors=yes)".into(),
        "EnvironmentFiles=@/bin (ignore_errors=yes)".into(),
    ] {
        let hub = Hub::new();
        hub.put("drop.env", &calendar_env(CAL));
        hub.put("moved.env", "HELVYX_SECRETS_DIR=/elsewhere\n");
        hub.put("show", &show.replace('@', &hub.0.display().to_string()));
        hub.init_writes_nothing(&show);
    }
}

#[test]
fn migrate_moves_the_token_and_keeps_the_rest_of_config_toml() {
    for (quoted, mode) in [
        (format!("\"{CAL}\""), 0o640),
        (format!("'{CAL}'"), 0o600),
        (format!("'''{CAL}'''"), 0o644),
    ] {
        let hub = Hub::new();
        let config = |value: &str| {
            format!(
                "# mine\nport = 8787\n[other]\ntoken = 'kept'\n\n[calendar] # here\n  token  =  {value}  # the \"token\"\ntimezone = 'UTC'\n"
            )
        };
        hub.put("config.toml", &config(&quoted));
        fs::set_permissions(hub.0.join("config.toml"), fs::Permissions::from_mode(mode)).unwrap();
        let (code, shown) = hub.run("calendar migrate");
        assert_eq!(code, 0, "{shown}");
        assert!(shown.starts_with("Token moved to "), "{shown}");
        assert_eq!(hub.get("secrets/calendar.env"), calendar_env(CAL));
        assert_eq!(hub.mode("secrets/calendar.env"), 0o640);
        assert_eq!(hub.get("config.toml"), config("\"\""));
        assert_eq!(hub.mode("config.toml"), mode);
        assert!(hub.restarted());
        let (code, shown) = hub.run("calendar migrate");
        assert_eq!(code, 0);
        assert!(shown.contains("nothing to migrate"), "{shown}");
    }

    let hub = Hub::new();
    let config = |cal: &str, ntfy: &str| {
        format!(
            "notifications = {{ ntfy_token = {ntfy}, desktop = false }}\ncalendar.token = {cal}\n"
        )
    };
    let cal = format!("'{CAL}'");
    hub.put("config.toml", &config(&cal, &format!("'{NTFY}'")));
    assert_eq!(hub.run("ntfy migrate").0, 0);
    assert_eq!(
        hub.get("secrets/ntfy.env"),
        format!("HELVYX_NTFY_TOKEN={NTFY}\n")
    );
    assert_eq!(hub.get("config.toml"), config(&cal, "\"\""));
}

#[test]
fn migrate_changes_nothing_it_does_not_understand() {
    for (command, config) in [
        // The errors of the TOML reader quote the line.
        ("calendar", format!("[calendar]\ntoken = \"{CAL}\n")),
        ("calendar", format!("[calendar]\ntoken = [\"{CAL}\"]\n")),
        ("calendar", format!("[calendar]\ntoken = \"{CAL}\\nA=1\"\n")),
        ("ntfy", format!("[notifications]\nntfy_token = \"{CAL}\"\n")),
    ] {
        let hub = Hub::new();
        hub.put("config.toml", &config);
        for lang in ["en", "fr"] {
            let (code, shown) = hub.run_in(lang, &format!("{command} migrate"), "");
            assert_eq!(code, 1, "{shown}");
            assert_eq!(hub.get("config.toml"), config);
            assert!(!hub.0.join("secrets").exists() && !hub.restarted());
        }
    }
    let hub = Hub::new();
    fs::create_dir(hub.0.join("config.toml")).unwrap();
    for command in ["calendar migrate", "calendar rotate", "ntfy migrate"] {
        let (code, shown) = hub.run(command);
        assert_eq!(code, 1);
        assert!(shown.contains("cannot be read"), "{shown}");
    }
    let (code, shown) = hub.run("calendar status");
    assert_eq!(code, 0);
    assert!(shown.contains("WARNING") && !shown.contains("nothing in config.toml"));
    assert!(!hub.0.join("secrets").exists());
}

#[test]
fn migrate_keeps_the_token_the_hub_already_uses() {
    let hub = Hub::new();
    hub.put(
        "config.toml",
        "[notifications]\nntfy_token = \"tk_leftover\"\n",
    );
    let used = format!("HELVYX_NTFY_TOKEN={NTFY}\n");
    hub.put("secrets/ntfy.env", &used);
    let (code, shown) = hub.run("ntfy migrate");
    assert_eq!(code, 0);
    assert!(
        shown.contains("kept") && !shown.contains("tk_leftover"),
        "{shown}"
    );
    assert_eq!(hub.get("secrets/ntfy.env"), used);
    assert!(!hub.get("config.toml").contains("tk_leftover"));
    // A comment is not a token in use.
    hub.put("config.toml", &format!("[calendar]\ntoken = '{CAL}'\n"));
    hub.put("secrets/calendar.env", "# HELVYX_CALENDAR_TOKEN=x\n");
    assert_eq!(hub.run("calendar migrate").0, 0);
    assert_eq!(hub.get("secrets/calendar.env"), calendar_env(CAL));
}

#[test]
fn migrate_keeps_a_token_in_use_from_another_secret_file() {
    for (command, file, variable, table) in [
        (
            "calendar",
            "ntfy.env",
            "HELVYX_CALENDAR_TOKEN",
            "[calendar]\ntoken",
        ),
        (
            "calendar",
            "database.env",
            "HELVYX_CALENDAR_TOKEN",
            "[calendar]\ntoken",
        ),
        (
            "ntfy",
            "calendar.env",
            "HELVYX_NTFY_TOKEN",
            "[notifications]\nntfy_token",
        ),
    ] {
        let hub = Hub::new();
        hub.put("config.toml", &format!("{table} = 'tk_leftover'\n"));
        let live = format!("OTHER=1\n{variable}={NTFY}\n");
        hub.put(&format!("secrets/{file}"), &live);
        let (code, shown) = hub.run(&format!("{command} migrate"));
        assert_eq!(code, 0);
        assert!(
            shown.contains(&format!("{file} already had a token")),
            "{shown}"
        );
        assert!(!hub.0.join(format!("secrets/{command}.env")).exists());
        assert_eq!(hub.get(&format!("secrets/{file}")), live);
        assert_eq!(hub.get("config.toml"), format!("{table} = \"\"\n"));
    }
    // A secret file that cannot be read may hold it: nothing is written.
    let hub = Hub::new();
    let config = format!("[calendar]\ntoken = '{CAL}'\n");
    hub.put("config.toml", &config);
    fs::create_dir_all(hub.0.join("secrets/database.env")).unwrap();
    assert_eq!(hub.run("calendar migrate").0, 1);
    assert_eq!(hub.get("config.toml"), config);
    assert!(!hub.0.join("secrets/calendar.env").exists() && !hub.restarted());
}

#[test]
fn rotate_replaces_the_token_and_a_link_is_never_written_through() {
    let hub = Hub::new();
    hub.put("real.toml", &format!("[calendar]\ntoken = '{CAL}'\n"));
    symlink("real.toml", hub.0.join("config.toml")).unwrap();
    hub.put("elsewhere.env", &calendar_env(CAL));
    fs::create_dir(hub.0.join("secrets")).unwrap();
    symlink("../elsewhere.env", hub.0.join("secrets/calendar.env")).unwrap();
    let (code, shown) = hub.run("calendar rotate");
    assert_eq!(code, 0, "{shown}");
    let first = hub.get("secrets/calendar.env");
    assert!(is_new_token(&first) && !shown.contains(first.trim().split_once('=').unwrap().1));
    assert_eq!(hub.get("elsewhere.env"), calendar_env(CAL));
    assert!(!hub.0.join("secrets/calendar.env").is_symlink());
    assert!(hub.0.join("config.toml").is_symlink());
    assert_eq!(hub.get("real.toml"), "[calendar]\ntoken = \"\"\n");
    assert!(hub.restarted());
    assert_eq!(hub.run("calendar rotate").0, 0);
    assert_ne!(hub.get("secrets/calendar.env"), first);
}

#[test]
fn a_failed_write_or_restart_is_told() {
    let hub = Hub::new();
    fs::create_dir_all(hub.0.join("secrets/calendar.env/x")).unwrap();
    assert_eq!(hub.run("calendar rotate").0, 1);
    assert!(!hub.0.join("secrets/.calendar.env.new").exists());
    assert!(!hub.restarted());
    let hub = Hub::new();
    hub.put("broken", "");
    let (code, shown) = hub.run("calendar rotate");
    assert_eq!(code, 5, "the code of systemctl");
    assert!(shown.contains("did not restart") && !shown.contains("New token"));
}

#[test]
fn ntfy_set_then_revoke() {
    let hub = Hub::new();
    for bad in ["", "abc-INVENTED\n", "tk_INVENTED\"x\n"] {
        assert_eq!(hub.run_in("fr", "ntfy set", bad).0, 1);
        assert!(!hub.0.join("secrets").exists() && !hub.restarted());
    }
    let (code, shown) = hub.run_in("en", "ntfy set", &format!("{NTFY}\n"));
    assert_eq!((code, shown.as_str()), (0, ""));
    assert_eq!(
        hub.get("secrets/ntfy.env"),
        format!("HELVYX_NTFY_TOKEN={NTFY}\n")
    );
    assert_eq!(hub.mode("secrets/ntfy.env"), 0o640);
    let calls = hub.get("calls");
    assert!(calls.contains("runuser -u helvyx -- "), "{calls}");
    assert!(calls.contains(" notify test\n"), "{calls}");
    assert!(!hub.0.join("config.toml").exists());

    fs::remove_file(hub.0.join("calls")).unwrap();
    for _ in 0..2 {
        let (code, shown) = hub.run("ntfy revoke");
        assert_eq!(code, 0);
        assert!(shown.starts_with("Local token deleted."), "{shown}");
        assert!(!hub.0.join("secrets/ntfy.env").exists());
    }
    assert!(hub.restarted());
}

#[test]
fn ntfy_revoke_also_empties_config_toml() {
    let hub = Hub::new();
    let config = |cal: &str, ntfy: &str| {
        format!("# mine\n[calendar]\ntoken = {cal}\n[notifications]\nntfy_token = {ntfy} # here\n")
    };
    let cal = format!("'{CAL}'");
    let ntfy = format!("'{NTFY}'");
    hub.put("config.toml", &config(&cal, &ntfy));
    fs::set_permissions(hub.0.join("config.toml"), fs::Permissions::from_mode(0o640)).unwrap();
    hub.put("secrets/ntfy.env", &format!("HELVYX_NTFY_TOKEN={NTFY}\n"));
    let (code, shown) = hub.run("ntfy revoke");
    assert_eq!(code, 0);
    assert!(shown.starts_with("Local token deleted."), "{shown}");
    assert_eq!(hub.get("config.toml"), config(&cal, "\"\""));
    assert_eq!(hub.mode("config.toml"), 0o640);
    assert_eq!(hub.run("ntfy status").1, "no token\n");
    assert!(hub.restarted());
}

#[test]
fn ntfy_revoke_with_an_unreadable_config_toml_changes_nothing_there_and_says_so() {
    let hub = Hub::new();
    let config = format!("ntfy_token = \"{NTFY}\n");
    hub.put("config.toml", &config);
    for (lang, says, end) in [
        ("en", "Not changed", "not fully revoked"),
        ("fr", "Non modifié", "pas entièrement révoqué"),
    ] {
        hub.put("secrets/ntfy.env", &format!("HELVYX_NTFY_TOKEN={NTFY}\n"));
        let (code, shown) = hub.run_in(lang, "ntfy revoke", "");
        assert_eq!(code, 1);
        assert!(shown.contains(says) && shown.contains(end), "{shown}");
        assert!(hub.restarted());
        assert_eq!(hub.get("config.toml"), config);
        assert!(!hub.0.join("secrets/ntfy.env").exists());
    }
}

#[test]
fn ntfy_revoke_leaves_no_half_written_copy() {
    let hub = Hub::new();
    let left = ["secrets/.ntfy.env.new", ".config.toml.new"];
    for name in left {
        hub.put(name, &format!("ntfy_token = '{NTFY}'\n"));
    }
    assert_eq!(hub.run("ntfy revoke").0, 0);
    for name in left {
        assert!(!hub.0.join(name).exists(), "{name}");
    }
    // The hub also takes the token from another file of secrets/: told, not changed.
    let other = format!("HELVYX_NTFY_TOKEN={NTFY}\n");
    hub.put("secrets/calendar.env", &other);
    let (code, shown) = hub.run("ntfy revoke");
    assert_eq!(code, 1);
    assert!(shown.starts_with("WARNING: ") && shown.contains("calendar.env still gives"));
    assert!(shown.contains("not fully revoked") && !shown.contains("Local token deleted"));
    assert_eq!(hub.get("secrets/calendar.env"), other);
    // One that cannot be read does not stop the restart.
    fs::create_dir(hub.0.join("secrets/database.env")).unwrap();
    fs::remove_file(hub.0.join("calls")).unwrap();
    let (code, shown) = hub.run("ntfy revoke");
    assert_eq!(code, 1);
    assert!(shown.starts_with("WARNING: ") && shown.contains("database.env"));
    assert!(hub.restarted());
}

#[test]
fn ntfy_revoke_deletes_the_rest_when_config_toml_cannot_be_rewritten() {
    let hub = Hub::new();
    let config = format!("[notifications]\nntfy_token = '{NTFY}'\n");
    hub.put("config.toml", &config);
    let secret = format!("HELVYX_NTFY_TOKEN={NTFY}\n");
    hub.put("secrets/ntfy.env", &secret);
    hub.put("secrets/.ntfy.env.new", &secret);
    // A folder with a file in it, in place of the temporary file: root cannot write there either.
    hub.put(".config.toml.new/x", "");
    let (code, shown) = hub.run("ntfy revoke");
    assert_eq!(code, 1);
    assert!(shown.contains("Not changed") && shown.contains(".config.toml.new not deleted"));
    assert!(shown.contains("not fully revoked"), "{shown}");
    assert_eq!(hub.get("config.toml"), config);
    assert!(!hub.0.join("secrets/ntfy.env").exists());
    assert!(!hub.0.join("secrets/.ntfy.env.new").exists());
    assert!(hub.restarted());
}

#[test]
fn ntfy_set_warns_when_the_hub_will_use_another_token() {
    for file in ["calendar.env", "database.env"] {
        let hub = Hub::new();
        hub.put(&format!("secrets/{file}"), "HELVYX_NTFY_TOKEN=test-old\n");
        let (code, shown) = hub.run_in("en", "ntfy set", &format!("{NTFY}\n"));
        assert_eq!(code, 0);
        assert!(shown.starts_with("WARNING: "), "{shown}");
        assert!(shown.contains(&format!("{file} also gives")) && !shown.contains("test-old"));
        assert!(hub.get("secrets/ntfy.env").contains(NTFY));
    }
}

/// Only root can give a file away. Another account runs this test again as root of a user namespace;
/// on GitHub, where that may be forbidden, with sudo. There it is never skipped.
#[test]
fn as_root_the_owners_are_the_right_ones() {
    const NAME: &str = "as_root_the_owners_are_the_right_ones";
    if fs::metadata("/proc/self").unwrap().uid() == 0 {
        return check_owners();
    }
    let on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
    let mut ways = vec![vec!["unshare", "--map-root-user", "--map-auto"]];
    if on_github {
        ways.push(vec!["sudo", "-n"]);
    }
    let mut reasons = String::new();
    for way in ways {
        let probe = "f=$(mktemp) && chown 1234:2345 \"$f\"; code=$?; rm -f \"$f\"; exit $code";
        let probe = Command::new(way[0])
            .args(&way[1..])
            .args(["sh", "-c", probe])
            .output();
        match probe {
            Ok(out) if out.status.success() => {
                let out = Command::new(way[0])
                    .args(&way[1..])
                    .arg(std::env::current_exe().unwrap())
                    .args(["--exact", NAME])
                    .output()
                    .unwrap();
                let shown = String::from_utf8_lossy(&out.stdout);
                assert!(
                    out.status.success() && shown.contains("1 passed"),
                    "as root with {}: {shown}{}",
                    way[0],
                    String::from_utf8_lossy(&out.stderr)
                );
                return;
            }
            Ok(out) => {
                let error = String::from_utf8_lossy(&out.stderr);
                reasons += &format!(" {}: {};", way[0], error.trim());
            }
            Err(e) => reasons += &format!(" {}: {e};", way[0]),
        }
    }
    assert!(!on_github, "no way to be root:{reasons}");
    // Not `eprintln!`: cargo hides it when a test passes.
    let _ = writeln!(
        std::io::stderr(),
        "skipped {NAME}: no way to be root:{reasons}"
    );
}

fn check_owners() {
    // Three different ids, none of them root's; the group of helvyx is the answer of tests/stub.sh.
    const HUB: (u32, u32) = (1234, 2345);
    const SECRET: (u32, u32) = (0, 3456);
    let hub = Hub::new();
    let give = |name: &str| chown(hub.0.join(name), Some(HUB.0), Some(HUB.1)).unwrap();
    hub.put(
        "config.toml",
        &format!("[calendar]\ntoken = '{CAL}'\n[notifications]\nntfy_token = '{NTFY}'\n"),
    );
    fs::set_permissions(hub.0.join("config.toml"), fs::Permissions::from_mode(0o640)).unwrap();
    give("config.toml");
    for (command, file) in [
        ("calendar migrate", "secrets/calendar.env"),
        ("ntfy migrate", "secrets/ntfy.env"),
    ] {
        assert_eq!(hub.run(command).0, 0, "{command}");
        assert_eq!(hub.owner("config.toml"), HUB, "{command}");
        assert_eq!(hub.mode("config.toml"), 0o640, "{command}");
        assert_eq!(hub.owner("secrets"), SECRET, "{command}");
        assert_eq!(hub.owner(file), SECRET, "{command}");
        assert_eq!(hub.mode(file), 0o640, "{command}");
    }
    assert!(!hub.get("config.toml").contains("INVENTED"));

    // The wrong owner is repaired; `rotate` also cleans config.toml.
    hub.put("config.toml", &format!("[calendar]\ntoken = '{CAL}'\n"));
    for name in ["secrets", "secrets/calendar.env", "secrets/ntfy.env"] {
        give(name);
    }
    assert_eq!(hub.run("calendar rotate").0, 0);
    assert_eq!(hub.run_in("en", "ntfy set", &format!("{NTFY}\n")).0, 0);
    for name in ["secrets", "secrets/calendar.env", "secrets/ntfy.env"] {
        assert_eq!(hub.owner(name), SECRET, "{name}");
    }
    assert_eq!(hub.owner("config.toml"), HUB);

    let hub = Hub::new();
    hub.put("nogroup", "");
    let (code, shown) = hub.run("calendar init");
    assert_eq!(code, 1);
    assert!(shown.contains("nothing written"), "{shown}");
    assert!(!hub.0.join("secrets").exists());
    fs::remove_file(hub.0.join("nogroup")).unwrap();
    assert_eq!(hub.run("calendar init").0, 0);
    assert_eq!(hub.owner("secrets"), SECRET);
    assert_eq!(hub.owner("secrets/calendar.env"), SECRET);
}

#[test]
fn a_token_typed_as_an_argument_is_refused_and_not_repeated() {
    let hub = Hub::new();
    for args in [
        format!("ntfy set {NTFY}"),
        format!("ntfy {NTFY}"),
        format!("ntfy set --token={NTFY}"),
        "calendar".into(),
    ] {
        let (code, shown) = hub.run(&args);
        assert_eq!(code, 2, "{args}");
        assert!(shown.contains("usage: helvyx token"), "{shown}");
    }
    assert_eq!(hub.run("--help").0, 0);
    assert!(!hub.0.join("secrets").exists());
}
