//! `helvyx token`: the calendar and ntfy tokens, kept in `secrets/*.env` and out of config.toml.
//! Runs as root on the server, before the service ever started and without its database.
//! A value is never printed, never in an error and never an argument of another program.
//! `Config::load` is not used here: it creates config.toml, with a token in it.

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use helvyx_core::config::random_hex;
use helvyx_core::lang::{self, Lang, tr};
use serde::Deserialize;
use std::fs;
use std::io::{ErrorKind, IsTerminal, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown, fchown};
use std::path::{Path, PathBuf};
use std::process::Command;
use toml::Spanned;

#[derive(Subcommand)]
pub enum TokenCmd {
    /// Token of the ICS address (secrets/calendar.env).
    Calendar {
        #[command(subcommand)]
        cmd: CalendarCmd,
    },
    /// Token of the ntfy account (secrets/ntfy.env).
    Ntfy {
        #[command(subcommand)]
        cmd: NtfyCmd,
    },
}

#[derive(Subcommand)]
pub enum CalendarCmd {
    /// Say where the token is, never its value.
    Status,
    /// New installation: write a token if there is none anywhere. In doubt, write nothing.
    Init,
    /// Move the token from config.toml to secrets/calendar.env, then restart.
    Migrate,
    /// New token, then restart: the old ICS address stops working.
    Rotate,
}

#[derive(Subcommand)]
pub enum NtfyCmd {
    /// Ask for the token (hidden input, or the first line of a pipe), restart, send a test.
    Set,
    /// Say whether there is a token, never its value.
    Status,
    /// Move the token from config.toml to secrets/ntfy.env, then restart.
    Migrate,
    /// Delete the local token, then restart.
    Revoke,
}

/// The message of clap repeats what was typed, and that may be a token.
pub fn parse_error(e: clap::Error) -> ! {
    if e.use_stderr() && std::env::args_os().nth(1).is_some_and(|a| a == "token") {
        eprintln!("usage: helvyx token calendar status|init|migrate|rotate");
        eprintln!("       helvyx token ntfy set|status|migrate|revoke");
        std::process::exit(2);
    }
    e.exit()
}

#[derive(Clone, Copy, PartialEq)]
enum Secret {
    Calendar,
    Ntfy,
}

impl Secret {
    fn variable(self) -> &'static str {
        match self {
            Self::Calendar => "HELVYX_CALENDAR_TOKEN",
            Self::Ntfy => "HELVYX_NTFY_TOKEN",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Ntfy => "ntfy",
        }
    }
}

struct Paths {
    config: PathBuf,
    secrets: PathBuf,
}

impl Paths {
    /// The system installation, unless the variables of the hub point elsewhere.
    fn from_env() -> Self {
        let var = |name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let config =
            var("HELVYX_CONFIG").unwrap_or_else(|| PathBuf::from("/srv/helvyx/config.toml"));
        let secrets = var("HELVYX_SECRETS_DIR").unwrap_or_else(|| config.with_file_name("secrets"));
        Self { config, secrets }
    }

    fn file(&self, secret: Secret) -> PathBuf {
        self.secrets.join(format!("{}.env", secret.name()))
    }
}

/// What is read from config.toml. No `Debug`: it holds the tokens.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Tables {
    lang: Option<String>,
    calendar: CalendarTable,
    notifications: NotificationsTable,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CalendarTable {
    token: Option<Spanned<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct NotificationsTable {
    ntfy_token: Option<Spanned<String>>,
}

#[derive(Default)]
struct Stored {
    text: String,
    tables: Tables,
}

impl Stored {
    /// `None`: there is no config.toml. The errors of `toml` quote the line, so only its number is kept.
    fn read(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            // A link to nothing is not a missing file.
            Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => return Ok(None),
            Err(e) => bail!(tr!(
                "{} cannot be read: {e}",
                "{} est illisible : {e}",
                path.display()
            )),
        };
        match toml::from_str(&text) {
            Ok(tables) => Ok(Some(Self { text, tables })),
            Err(e) => {
                let at = e.span().map_or(0, |s| s.start);
                let line = 1 + text.bytes().take(at).filter(|b| *b == b'\n').count();
                bail!(tr!(
                    "{} is not valid, see line {line} (not shown: it may hold a token)",
                    "{} n'est pas valide, voir ligne {line} (non affichée : elle peut contenir un jeton)",
                    path.display()
                ))
            }
        }
    }

    fn token(&self, secret: Secret) -> Option<&Spanned<String>> {
        match secret {
            Secret::Calendar => self.tables.calendar.token.as_ref(),
            Secret::Ntfy => self.tables.notifications.ntfy_token.as_ref(),
        }
        .filter(|t| !t.get_ref().is_empty())
    }

    /// The text with `""` in place of the token, every other byte kept.
    fn without(&self, secret: Secret) -> Result<String> {
        let mut text = self.text.clone();
        if let Some(token) = self.token(secret) {
            text.replace_range(token.span(), "\"\"");
        }
        // Never replace config.toml with a text that says anything else than before.
        let (table, key) = match secret {
            Secret::Calendar => ("calendar", "token"),
            Secret::Ntfy => ("notifications", "ntfy_token"),
        };
        let mut want: toml::Table = toml::from_str(&self.text).unwrap_or_default();
        if let Some(value) = want.get_mut(table).and_then(|t| t.get_mut(key)) {
            *value = "".into();
        }
        if toml::from_str::<toml::Table>(&text).ok() != Some(want) {
            bail!(tr(
                "the token cannot be removed safely from config.toml: file not changed",
                "impossible de retirer le jeton de config.toml sans risque : fichier non modifié"
            ));
        }
        Ok(text)
    }
}

pub fn run(cmd: TokenCmd) -> Result<()> {
    let paths = Paths::from_env();
    let env_lang = std::env::var("HELVYX_LANG")
        .ok()
        .and_then(|v| Lang::parse(&v));
    // Before config.toml is read: that can fail, with a message.
    lang::set_default(env_lang.unwrap_or_default());
    let config = Stored::read(&paths.config);
    let stored = config.as_ref().ok().and_then(Option::as_ref);
    if let Some(lang) = env_lang.or_else(|| Lang::parse(stored?.tables.lang.as_deref()?)) {
        lang::set_default(lang);
    }
    match cmd {
        TokenCmd::Calendar { cmd } => match cmd {
            CalendarCmd::Status => status(Secret::Calendar, &paths, config),
            CalendarCmd::Init => init(&paths, config),
            CalendarCmd::Migrate => migrate(Secret::Calendar, &paths, config?),
            CalendarCmd::Rotate => rotate(&paths, config?),
        },
        TokenCmd::Ntfy { cmd } => match cmd {
            NtfyCmd::Set => set(&paths),
            NtfyCmd::Status => status(Secret::Ntfy, &paths, config),
            NtfyCmd::Migrate => migrate(Secret::Ntfy, &paths, config?),
            NtfyCmd::Revoke => revoke(&paths, config),
        },
    }
}

fn status(secret: Secret, paths: &Paths, config: Result<Option<Stored>>) -> Result<()> {
    let path = paths.file(secret);
    let file = path.display();
    let line = match (fs::metadata(&path), secret) {
        (Ok(m), Secret::Calendar) if m.len() > 0 => tr!("token in {file}", "jeton dans {file}"),
        (Ok(m), Secret::Ntfy) if m.len() > 0 => {
            tr!("token present ({file})", "jeton présent ({file})")
        }
        (Err(e), _) if e.kind() != ErrorKind::NotFound => {
            tr!("{file} cannot be read: {e}", "{file} est illisible : {e}")
        }
        (_, Secret::Calendar) => tr!("no file {file}", "pas de fichier {file}"),
        (_, Secret::Ntfy) => tr("no token", "aucun jeton").to_string(),
    };
    println!("{line}");
    match config {
        Err(e) => println!("{}", tr!("WARNING: {e}", "ATTENTION : {e}")),
        Ok(Some(c)) if c.token(secret).is_some() => println!(
            "{}",
            tr!(
                "WARNING: a token is still in {} (run: helvyx token {} migrate)",
                "ATTENTION : un jeton est encore dans {} (lance : helvyx token {} migrate)",
                paths.config.display(),
                secret.name()
            )
        ),
        Ok(_) if secret == Secret::Calendar => {
            println!("{}", tr("nothing in config.toml", "rien dans config.toml"));
        }
        Ok(_) => {}
    }
    Ok(())
}

/// An existing installation keeps its token: any sign of one, or of a doubt, and nothing is written.
fn init(paths: &Paths, config: Result<Option<Stored>>) -> Result<()> {
    let file = paths.file(Secret::Calendar);
    if fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
        return Ok(());
    }
    // Any line about the calendar is a doubt, even without a token.
    let config_is_new = config.is_ok_and(|c| {
        c.is_none_or(|c| {
            c.token(Secret::Calendar).is_none()
                && !c.text.lines().any(|l| {
                    !l.trim_start().starts_with('#') && l.to_lowercase().contains("calendar")
                })
        })
    });
    if !config_is_new
        || !matches!(folder_has_token(&paths.secrets), Ok(false))
        || !matches!(unit_has_token(paths), Ok(false))
    {
        return Ok(());
    }
    write_token(Secret::Calendar, paths, &random_hex(24), secret_owner()?)?;
    println!(
        "{}",
        tr!(
            "ICS token written to {}.",
            "Jeton ICS écrit dans {}.",
            file.display()
        )
    );
    Ok(())
}

fn migrate(secret: Secret, paths: &Paths, config: Option<Stored>) -> Result<()> {
    let from = paths.config.display();
    let Some((config, token)) = config
        .as_ref()
        .and_then(|c| Some((c, c.token(secret)?.get_ref())))
    else {
        println!(
            "{}",
            tr!(
                "No {} token in {from}: nothing to migrate.",
                "Aucun jeton {} dans {from} : rien à migrer.",
                secret.name()
            )
        );
        return Ok(());
    };
    if secret == Secret::Ntfy && !token.starts_with("tk_") {
        bail!(tr!(
            "the token in {from} does not start with tk_: nothing changed, check it by hand",
            "le jeton dans {from} ne commence pas par tk_ : rien touché, à vérifier à la main"
        ));
    }
    let cleaned = config.without(secret)?;
    // The hub already prefers the files: their token is the one in use, the other is a leftover.
    let kept = in_use(paths, secret)?;
    if kept.is_none() {
        write_token(secret, paths, token, secret_owner()?)?;
    }
    replace_config(&paths.config, &cleaned)?;
    restart();
    println!(
        "{}",
        if let Some(file) = kept {
            let file = file.display();
            tr!(
                "{file} already had a token: kept. Old one removed from config.toml, helvyx restarted.",
                "{file} avait déjà un jeton : gardé. L'ancien est retiré de config.toml, helvyx redémarré."
            )
        } else {
            let file = paths.file(secret);
            let file = file.display();
            tr!(
                "Token moved to {file}, config.toml cleaned, helvyx restarted.",
                "Jeton déplacé vers {file}, config.toml nettoyé, helvyx redémarré."
            )
        }
    );
    Ok(())
}

fn rotate(paths: &Paths, config: Option<Stored>) -> Result<()> {
    // Left in config.toml, the old value would be ignored (the file wins), but it is removed.
    let cleaned = config
        .filter(|c| c.token(Secret::Calendar).is_some())
        .map(|c| c.without(Secret::Calendar))
        .transpose()?;
    write_token(Secret::Calendar, paths, &random_hex(24), secret_owner()?)?;
    if let Some(text) = cleaned {
        replace_config(&paths.config, &text)?;
    }
    restart();
    println!(
        "{}",
        tr(
            "New token in place. The old ICS address no longer works: read the new one with “helvyx connect”.",
            "Nouveau jeton en place. L'ancienne URL ICS ne fonctionne plus : lis la nouvelle avec « helvyx connect »."
        )
    );
    Ok(())
}

fn set(paths: &Paths) -> Result<()> {
    let typed = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(tr(
            "ntfy token (starts with tk_), hidden input: ",
            "Jeton ntfy (commence par tk_), saisie masquée : ",
        ))?
    } else {
        crate::read_password_line(std::io::stdin().lock())?
    };
    let token = typed.trim();
    if !token.starts_with("tk_") {
        bail!(tr(
            "the token must start with tk_",
            "le jeton doit commencer par tk_"
        ));
    }
    write_token(Secret::Ntfy, paths, token, secret_owner()?)?;
    match in_use(paths, Secret::Ntfy) {
        Ok(Some(other)) if other != paths.file(Secret::Ntfy) => println!(
            "{}",
            tr!(
                "WARNING: {} also gives an ntfy token, and the hub uses that one, not the new one",
                "ATTENTION : {} donne aussi un jeton ntfy, et Helvyx utilise celui-là, pas le nouveau",
                other.display()
            )
        ),
        Ok(_) => {}
        Err(e) => println!("{}", tr!("WARNING: {e:#}", "ATTENTION : {e:#}")),
    }
    restart();
    // The service needs a moment before its first notification.
    std::thread::sleep(std::time::Duration::from_secs(2));
    let data = std::env::var_os("HELVYX_DATA_DIR")
        .map_or_else(|| paths.config.with_file_name("data"), PathBuf::from);
    // The test reads the token in the file, like the service: an older one in the environment would win.
    let sent = Command::new("runuser")
        .args(["-u", "helvyx", "--"])
        .arg(std::env::current_exe()?)
        .args(["notify", "test"])
        .env("HELVYX_CONFIG", &paths.config)
        .env("HELVYX_SECRETS_DIR", &paths.secrets)
        .env("HELVYX_DATA_DIR", data)
        .env_remove(Secret::Ntfy.variable())
        .status();
    if !sent.is_ok_and(|s| s.success()) {
        println!(
            "{}",
            tr(
                "Test failed: see “helvyx notify history” and docs/exploitation/NTFY.md",
                "Test échoué : voir « helvyx notify history » et docs/exploitation/NTFY.md"
            )
        );
    }
    Ok(())
}

/// Ends every use of the token here, also the value of config.toml that the hub would fall back to.
/// Nothing stops it on the way: what fails is told, the rest is deleted, the hub restarts, the code is 1.
fn revoke(paths: &Paths, config: Result<Option<Stored>>) -> Result<()> {
    let mut problems = Vec::new();
    let cleaned = config.and_then(|c| {
        c.filter(|c| c.token(Secret::Ntfy).is_some())
            .map(|c| replace_config(&paths.config, &c.without(Secret::Ntfy)?))
            .transpose()
    });
    if let Err(e) = cleaned {
        problems.push(tr!(
            "{e:#}. Not changed: the hub may still find an ntfy_token there.",
            "{e:#}. Non modifié : Helvyx peut encore y trouver un ntfy_token."
        ));
    }
    let file = paths.file(Secret::Ntfy);
    let config = fs::canonicalize(&paths.config).unwrap_or_else(|_| paths.config.clone());
    // A write that was stopped can leave a copy of the token beside each file.
    for path in [temporary(&config), temporary(&file), file] {
        if let Err(e) = remove(&path) {
            let path = path.display();
            problems.push(tr!("{path} not deleted: {e}", "{path} non supprimé : {e}"));
        }
    }
    match in_use(paths, Secret::Ntfy) {
        Ok(Some(other)) => problems.push(tr!(
            "{} still gives an ntfy token to the hub: not changed",
            "{} donne encore un jeton ntfy à Helvyx : non modifié",
            other.display()
        )),
        Ok(None) => {}
        Err(e) => problems.push(format!("{e:#}")),
    }
    // Before the restart: if that fails, the command ends there.
    for problem in &problems {
        println!("{}", tr!("WARNING: {problem}", "ATTENTION : {problem}"));
    }
    restart();
    if !problems.is_empty() {
        bail!(tr(
            "token not fully revoked, see the warnings above. Revoke it on ntfy.sh too (account → Access tokens).",
            "jeton pas entièrement révoqué, voir les avertissements ci-dessus. Révoque-le aussi sur ntfy.sh (compte → Access tokens)."
        ));
    }
    println!(
        "{}",
        tr(
            "Local token deleted. Revoke it on ntfy.sh too (account → Access tokens).",
            "Jeton local supprimé. Révoque-le aussi sur ntfy.sh (compte → Access tokens)."
        )
    );
    Ok(())
}

/// The files are already written: on failure say so, and end with the code of systemctl.
fn restart() {
    let done = Command::new("systemctl")
        .args(["restart", "helvyx"])
        .status();
    if done.as_ref().is_ok_and(|s| s.success()) {
        return;
    }
    eprintln!(
        "{}",
        tr(
            "The files are changed, but helvyx did not restart: systemctl restart helvyx",
            "Les fichiers sont modifiés, mais helvyx n'a pas redémarré : systemctl restart helvyx"
        )
    );
    std::process::exit(done.ok().and_then(|s| s.code()).unwrap_or(1));
}

/// The file that gives the hub this token. The hub reads every variable in each of the three, the last wins.
fn in_use(paths: &Paths, secret: Secret) -> Result<Option<PathBuf>> {
    for name in ["database.env", "calendar.env", "ntfy.env"] {
        let file = paths.secrets.join(name);
        if has_value(&file, secret)? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// Does this file give the hub a value? Same reading as the hub: `KEY=VALUE`, quotes removed.
fn has_value(file: &Path, secret: Secret) -> Result<bool> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(text.lines().any(|line| {
            line.trim().split_once('=').is_some_and(|(key, value)| {
                key.trim() == secret.variable()
                    && !value.trim().trim_matches(['"', '\'']).is_empty()
            })
        })),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| file.display().to_string()),
    }
}

/// `HELVYX_CALENDAR_TOKEN = something` anywhere in the line, comments included: a doubt is enough.
fn mentions_token(line: &str) -> bool {
    line.split(Secret::Calendar.variable()).skip(1).any(|rest| {
        rest.trim_start().strip_prefix('=').is_some_and(|value| {
            !value
                .trim_start_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .is_empty()
        })
    })
}

/// Text of a plain file. A pipe or a device would block, a folder is a doubt.
fn read_plain(path: &Path) -> Result<String> {
    if !fs::metadata(path)?.is_file() {
        bail!("not a file");
    }
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

/// Is there a calendar token in any file of `secrets/`? What cannot be read is an error.
fn folder_has_token(dir: &Path) -> Result<bool> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound && !dir.is_symlink() => return Ok(false),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        // Left by a write that was stopped before its rename: that token was never in use.
        if entry.path() == temporary(&dir.join("calendar.env")) {
            continue;
        }
        // A link to a folder is not followed: `read_plain` refuses it.
        let found = if entry.file_type()?.is_dir() {
            folder_has_token(&entry.path())?
        } else {
            read_plain(&entry.path())?.lines().any(mentions_token)
        };
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A systemd setting can hold the token too (`Environment=`, another `EnvironmentFile=`), or send the hub
/// to read elsewhere. What cannot be read is an error.
fn unit_has_token(paths: &Paths) -> Result<bool> {
    let shown = Command::new("systemctl")
        .args(["show", "helvyx", "-p", "Environment"])
        .args(["-p", "EnvironmentFiles"])
        .output()?;
    if !shown.status.success() {
        bail!("systemctl show");
    }
    let moved = ["HELVYX_CONFIG", "HELVYX_SECRETS_DIR"];
    for line in String::from_utf8_lossy(&shown.stdout).lines() {
        if let Some(vars) = line.strip_prefix("Environment=") {
            let filled = vars.split("HELVYX_CALENDAR_TOKEN=").skip(1).any(|value| {
                value
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && c != '"')
            });
            // The folders this command works on do not count; any other one is a doubt.
            let usual = [
                format!("HELVYX_CONFIG={}", paths.config.display()),
                format!("HELVYX_SECRETS_DIR={}", paths.secrets.display()),
            ];
            let elsewhere = vars
                .split_whitespace()
                .filter(|word| !usual.iter().any(|u| u == word))
                .any(|word| moved.iter().any(|name| word.contains(&format!("{name}="))));
            if filled || elsewhere {
                return Ok(true);
            }
        } else if let Some(file) = line.strip_prefix("EnvironmentFiles=") {
            let file = file.split(" (ignore_errors=").next().unwrap_or(file);
            // shortcut: a pattern is a doubt, expand it if someone uses one for this unit.
            if file.contains(['*', '?', '[']) {
                return Ok(true);
            }
            let path = Path::new(file);
            if file.is_empty()
                || fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
            {
                continue;
            }
            let found = read_plain(path)?.lines().any(|line| {
                let active = line.split(['#', ';']).next().unwrap_or_default();
                moved.iter().any(|name| active.contains(name))
                    || (active.contains(Secret::Calendar.variable()) && mentions_token(line))
            });
            if found {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// root:helvyx for a secret when root runs the command. Another account can only write its own files.
fn secret_owner() -> Result<Option<(u32, u32)>> {
    if fs::metadata("/proc/self")?.uid() != 0 {
        return Ok(None);
    }
    let shown = Command::new("getent").args(["group", "helvyx"]).output();
    let gid = shown.ok().and_then(|out| {
        let line = String::from_utf8(out.stdout).ok()?;
        line.trim().split(':').nth(2)?.parse().ok()
    });
    let gid = gid.context(tr(
        "there is no group “helvyx”: nothing written",
        "le groupe « helvyx » n'existe pas : rien n'est écrit",
    ))?;
    Ok(Some((0, gid)))
}

fn write_token(
    secret: Secret,
    paths: &Paths,
    value: &str,
    owner: Option<(u32, u32)>,
) -> Result<()> {
    // systemd and the hub must read back the same value: no quote, no escape, no second line.
    if value.trim() != value || value.contains(|c: char| c.is_control() || "\"'\\".contains(c)) {
        bail!(tr(
            "the token has a space at an end, a quote, a backslash or a line break: nothing changed, check it by hand",
            "le jeton a un espace au bout, un guillemet, une barre oblique inverse ou un retour à la ligne : rien touché, à vérifier à la main"
        ));
    }
    let dir = &paths.secrets;
    (|| {
        fs::create_dir_all(dir)?;
        if let Some((uid, gid)) = owner {
            chown(dir, Some(uid), Some(gid))?;
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o750))
    })()
    .with_context(|| dir.display().to_string())?;
    let file = paths.file(secret);
    let text = format!("{}={value}\n", secret.variable());
    replace(&file, &text, owner, 0o640).with_context(|| file.display().to_string())
}

/// config.toml keeps its owner and mode. A link stays a link: the file it points to is replaced.
fn replace_config(path: &Path, text: &str) -> Result<()> {
    (|| {
        let path = fs::canonicalize(path)?;
        let old = fs::metadata(&path)?;
        replace(
            &path,
            text,
            Some((old.uid(), old.gid())),
            old.mode() & 0o7777,
        )
    })()
    .with_context(|| path.display().to_string())
}

/// Whole or not at all: a new file in the same folder, renamed over the old one.
fn replace(path: &Path, text: &str, owner: Option<(u32, u32)>, mode: u32) -> std::io::Result<()> {
    let new = temporary(path);
    let done = prepare(&new, text, owner, mode).and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

/// Always the same name, so that a write that was stopped leaves one file at most, replaced by the next.
fn temporary(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.new"))
}

/// A file that is not there is fine.
fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn prepare(new: &Path, text: &str, owner: Option<(u32, u32)>, mode: u32) -> std::io::Result<()> {
    remove(new)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(new)?;
    file.write_all(text.as_bytes())?;
    if let Some((uid, gid)) = owner {
        fchown(&file, Some(uid), Some(gid))?;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(text: &str) -> Stored {
        Stored {
            text: text.into(),
            tables: toml::from_str(text).unwrap_or_else(|_| panic!("not TOML: {text}")),
        }
    }

    #[test]
    fn only_the_value_of_the_right_key_is_removed() {
        // «» marks the value.
        for marked in [
            "[calendar]\ntoken = «\"abc\"»\n",
            "[calendar]\ntoken = «'abc'» # my \"token\"\n",
            "  [ calendar ]\r\n\ttoken   =   «\"abc\"»   # é\r\nport = 1",
            "[x]\ntoken = \"no\"\n[calendar] # token = \"no\"\n\"token\" = «\"abc\"»\n[y]\ntoken = 'no'\n",
            "calendar.token = «'''abc'''»\n",
            "calendar = { timezone = \"UTC\", token = «\"\"\"\nabc\"\"\"» }\n",
            "[calendar]\ntoken = «\"\\u0061bc\"»",
            "note = \"\"\"\n[calendar]\ntoken = \"no\"\n\"\"\"\n[calendar]\ntoken = «\"abc\"»\n",
            "\u{feff}[calendar]\ntoken = «\"abc\"»\n",
        ] {
            let text = marked.replace(['«', '»'], "");
            let (head, rest) = marked.split_once('«').unwrap();
            let want = format!("{head}\"\"{}", rest.split_once('»').unwrap().1);
            let config = stored(&text);
            assert_eq!(
                config.token(Secret::Calendar).unwrap().get_ref(),
                "abc",
                "{text}"
            );
            assert!(config.token(Secret::Ntfy).is_none(), "{text}");
            assert_eq!(config.without(Secret::Calendar).unwrap(), want);
        }
        let none = stored(
            "token = \"no\"\nntfy_token = \"no\"\n[calendar]\ntoken = \"\"\nntfy_token = \"no\"\n\
             [notifications]\ntoken = \"no\"\n[Notifications]\nntfy_token = \"no\"\n",
        );
        assert!(none.token(Secret::Calendar).is_none());
        assert!(none.token(Secret::Ntfy).is_none());
    }

    #[test]
    fn a_write_stopped_before_its_rename_changes_nothing_and_the_next_one_cleans_up() {
        let dir = std::env::temp_dir().join(format!("helvyx-token-stop-{}", random_hex(4)));
        let paths = Paths {
            config: dir.join("config.toml"),
            secrets: dir.clone(),
        };
        fs::create_dir_all(&dir).unwrap();
        let file = paths.file(Secret::Calendar);
        fs::write(&file, "HELVYX_CALENDAR_TOKEN=old\n").unwrap();
        prepare(&temporary(&file), "HELVYX_CALENDAR_TOKEN=half", None, 0o640).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "HELVYX_CALENDAR_TOKEN=old\n"
        );
        // The leftover alone is not a token in use.
        fs::remove_file(&file).unwrap();
        assert!(!folder_has_token(&dir).unwrap());
        write_token(Secret::Calendar, &paths, "new", None).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "HELVYX_CALENDAR_TOKEN=new\n"
        );
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o7777, 0o640);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "leftover file");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_value_the_hub_would_read_differently_is_refused() {
        let paths = Paths {
            config: "/nonexistent/config.toml".into(),
            secrets: "/nonexistent/secrets".into(),
        };
        for bad in ["a\nb", " a", "a ", "\"a\"", "a'b", "a\\b"] {
            let error = write_token(Secret::Ntfy, &paths, bad, None)
                .unwrap_err()
                .to_string();
            assert!(error.contains("nothing changed"), "{error}");
        }
    }
}
