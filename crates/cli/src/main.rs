mod token;
mod widget;

use anyhow::{Context, Result, bail};
use helvyx_core::lang::{plural, tr};

use clap::{Parser, Subcommand};
use helvyx_core::config::Config;
use helvyx_core::db;
use helvyx_core::models::Source;
use helvyx_core::stamp::Stamp;
use helvyx_ingest::Engine;
use helvyx_ingest::manage::{self, SourceError};
use helvyx_notify::Notifier;
use std::io::IsTerminal;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Parser)]
#[command(name = "helvyx", version = helvyx_core::app_version(), about = "Helvyx — personal hub (Rust)")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the web server and the 3-day sync scheduler.
    Serve {
        #[arg(long)]
        bind: Option<String>,
        #[arg(long)]
        port: Option<u16>,
    },
    /// Manage the single local account.
    User {
        #[command(subcommand)]
        cmd: UserCmd,
    },
    /// Manage ingestion sources.
    Source {
        #[command(subcommand)]
        cmd: SourceCmd,
    },
    /// Run a sync now.
    Sync {
        #[arg(long)]
        source: Option<i64>,
        /// Do not send notifications for this run.
        #[arg(long, default_value_t = false)]
        quiet: bool,
    },
    /// Print the readiness checklist: what works, what is missing, what to do.
    Doctor {
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Print the URL, ntfy topic and QR code to connect a phone.
    Connect,
    /// Notifications: test send, digest preview, history.
    Notify {
        #[command(subcommand)]
        cmd: NotifyCmd,
    },
    /// Read-only token for AI agents (GET only, see docs/exploitation/SERVER.md).
    Agent {
        #[command(subcommand)]
        cmd: AgentCmd,
    },
    /// Calendar and ntfy tokens in secrets/ (as root on the server, no database needed).
    Token {
        #[command(subcommand)]
        cmd: token::TokenCmd,
    },
    /// Print today's tasks and events for a desktop bar (see docs/guides/WIDGET.md).
    Widget {
        /// JSON of the Noctalia plugin instead of Waybar or SwiftBar.
        #[arg(long)]
        panel: bool,
    },
}

#[derive(Subcommand)]
enum AgentCmd {
    /// Create the agent token and print it once. Replaces the previous one.
    Token,
    /// Revoke the agent token: agents get 401 again.
    Revoke,
}

#[derive(Subcommand)]
enum NotifyCmd {
    /// Send a test notification now on every configured channel.
    Test,
    /// Send today's digest now (preview; the morning one still goes out).
    Digest,
    /// Send a custom notification (used by systemd OnFailure alerts).
    Send {
        title: String,
        body: String,
        /// Low priority, no warning sign: for good news.
        #[arg(long)]
        quiet: bool,
    },
    /// Show the most recent notifications.
    History {
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
}

#[derive(Subcommand)]
enum UserCmd {
    Add {
        username: String,
        /// Read the password from stdin (first line) instead of the hidden prompt.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Change a password and close every open session of the account.
    Passwd {
        username: String,
        /// Read the new password from stdin (first line) instead of the hidden prompt.
        #[arg(long)]
        password_stdin: bool,
    },
    List,
}

#[derive(Subcommand)]
enum SourceCmd {
    AddLocal {
        name: String,
        path: String,
        #[arg(long)]
        category: Option<String>,
    },
    AddIcs {
        name: String,
        url: String,
        #[arg(long)]
        category: Option<String>,
    },
    List,
    /// Remove a source and everything it imported (items, documents, events).
    Remove {
        id: i64,
    },
    /// List the source kinds this build supports.
    Kinds,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::try_parse().unwrap_or_else(|e| token::parse_error(e));
    // The logs go to stdout, where a desktop bar reads the JSON of the widget.
    if !matches!(cli.cmd, Cmd::Widget { .. }) {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "helvyx=info,tower_http=warn".into()),
            )
            .init();
    }

    match cli.cmd {
        Cmd::Serve { bind, port } => serve(bind, port).await,
        Cmd::User { cmd } => user(cmd).await,
        Cmd::Source { cmd } => source(cmd).await,
        Cmd::Sync { source, quiet } => sync(source, quiet).await,
        Cmd::Doctor { json } => doctor(json).await,
        Cmd::Connect => connect().await,
        Cmd::Notify { cmd } => notify(cmd).await,
        Cmd::Agent { cmd } => agent(cmd).await,
        Cmd::Token { cmd } => token::run(cmd),
        Cmd::Widget { panel } => widget::run(panel).await,
    }
}

async fn serve(bind: Option<String>, port: Option<u16>) -> Result<()> {
    let mut cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    if let Some(b) = bind {
        cfg.server.bind = b;
    }
    if let Some(p) = port {
        cfg.server.port = p;
    }
    // Tokens still in config.toml keep working; say so once, never with the value.
    for warning in cfg.secret_warnings() {
        tracing::warn!("{warning}");
    }
    let addr = cfg.bind_addr();
    let state = helvyx_server::build_state(cfg.clone()).await?;

    // Automatic sync: schedule from the UI (settings key `sync`), checked
    // every 30 s; a first run shortly after boot when run_on_start is set.
    tokio::spawn(helvyx_ingest::scheduler::run(
        state.engine.clone(),
        cfg.sync.run_on_start,
    ));

    // Changes made by other processes (`helvyx sync`, `helvyx source …`) reach the open pages.
    tokio::spawn(helvyx_server::listen_for_refresh(state.clone()));

    // Notification worker: reminders 7/3/1, overdue push, daily digest,
    // then send what is due. Every minute so the digest is on time; each
    // tick is a few indexed queries.
    let worker_pool = state.pool.clone();
    let worker_notifier = state.notifier.clone();
    let worker_cfg = state.cfg.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            match helvyx_ingest::run_cycle(
                &worker_pool,
                &worker_notifier,
                &worker_cfg.server.base_url,
            )
            .await
            {
                Ok((sent, failed)) if sent + failed > 0 => {
                    tracing::info!(
                        "{}",
                        tr!(
                            "notifications: {sent} sent, {failed} failed",
                            "notifications: {sent} envoyée(s), {failed} échec(s)"
                        )
                    );
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("notification worker: {e}"),
            }
        }
    });

    let stopper = state.clone();
    let app = helvyx_server::router(state);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!("helvyx listening on http://{addr}");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            // Close open SSE streams, otherwise graceful shutdown waits for
            // every dashboard tab until systemd kills the process.
            stopper.begin_shutdown();
        })
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

/// First line of `input`, without its LF or CRLF ending. Nothing else is trimmed.
fn read_password_line(mut input: impl std::io::BufRead) -> Result<String> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

/// A new password, from stdin or typed twice. Never from an argument: every user of the
/// machine can read those (`ps`).
fn ask_password(command: &str, username: &str, from_stdin: bool) -> Result<String> {
    if from_stdin {
        if std::io::stdin().is_terminal() {
            bail!(tr!(
                "--password-stdin reads the password from a pipe, not from a terminal: \
                 printf '%s\\n' PASSWORD | helvyx user {command} {username} --password-stdin",
                "--password-stdin lit le mot de passe dans un tube, pas dans un terminal : \
                 printf '%s\\n' MOT_DE_PASSE | helvyx user {command} {username} --password-stdin"
            ));
        }
        return read_password_line(std::io::stdin().lock());
    }
    let first = rpassword::prompt_password(tr!(
        "Password for {username}: ",
        "Mot de passe pour {username} : "
    ))?;
    let second =
        rpassword::prompt_password(tr("Confirm password: ", "Confirmer le mot de passe : "))?;
    if first != second {
        bail!(tr(
            "passwords do not match",
            "les mots de passe ne correspondent pas"
        ));
    }
    Ok(first)
}

async fn user(cmd: UserCmd) -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    match cmd {
        UserCmd::Add {
            username,
            password_stdin,
        } => {
            let password = ask_password("add", &username, password_stdin)?;
            let user = helvyx_core::auth::create_user(&pool, &username, &password).await?;
            println!(
                "{}",
                tr!(
                    "user created: {} (id {})",
                    "utilisateur créé : {} (id {})",
                    user.username,
                    user.id
                )
            );
        }
        UserCmd::Passwd {
            username,
            password_stdin,
        } => {
            let password = ask_password("passwd", &username, password_stdin)?;
            let closed = helvyx_core::auth::set_password(&pool, &username, &password).await?;
            println!(
                "{}",
                tr!(
                    "password changed: {username} ({})",
                    "mot de passe changé : {username} ({})",
                    plural(
                        closed as i64,
                        "session closed",
                        "sessions closed",
                        "session fermée",
                        "sessions fermées"
                    )
                )
            );
        }
        UserCmd::List => {
            let rows: Vec<(i64, String, Stamp)> =
                sqlx::query_as("SELECT id, username, created_at FROM users ORDER BY id")
                    .fetch_all(&pool)
                    .await?;
            for (id, name, created) in rows {
                println!("{id:>3}  {name:<20} {created}");
            }
        }
    }
    Ok(())
}

/// Same URL/path is the same source, even if the category was typed
/// differently. Prevents duplicates across repeated `source add` calls.
async fn source(cmd: SourceCmd) -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    match cmd {
        SourceCmd::AddLocal {
            name,
            path,
            category,
        } => {
            // The CLI is the admin path: no local_roots restriction.
            match manage::add_local(
                &pool,
                &cfg.paths.data_dir,
                &name,
                &path,
                category.as_deref(),
                None,
            )
            .await
            {
                Ok(_) => {
                    db::notify_refresh(&pool).await;
                    println!(
                        "{}",
                        tr!(
                            "local source added: {name}",
                            "source locale ajoutée : {name}"
                        )
                    );
                }
                Err(SourceError::Duplicate(id)) => {
                    println!(
                        "{}",
                        tr!(
                            "local source already exists (#{id}): {name}",
                            "source locale déjà présente (#{id}) : {name}"
                        )
                    );
                }
                Err(e) => bail!("{e}"),
            }
        }
        SourceCmd::AddIcs {
            name,
            url,
            category,
        } => {
            match manage::add_ics(
                &pool,
                &cfg.paths.data_dir,
                &name,
                &url,
                category.as_deref(),
                cfg.sources.allow_private_ics,
            )
            .await
            {
                Ok(_) => {
                    db::notify_refresh(&pool).await;
                    let hint = manage::url_hint(&url);
                    println!(
                        "{}",
                        tr!(
                            "ICS source added: {name} ({hint})",
                            "source ICS ajoutée : {name} ({hint})"
                        )
                    );
                }
                Err(SourceError::Duplicate(id)) => {
                    println!(
                        "{}",
                        tr!(
                            "ICS source already exists (#{id}): {name}",
                            "source ICS déjà présente (#{id}) : {name}"
                        )
                    );
                }
                Err(e) => bail!("{e}"),
            }
        }
        SourceCmd::List => {
            let rows: Vec<Source> = sqlx::query_as("SELECT * FROM sources ORDER BY id")
                .fetch_all(&pool)
                .await?;
            if rows.is_empty() {
                println!("{}", tr("no sources", "aucune source"));
            }
            for s in rows {
                println!(
                    "{:>3}  {:<10} {:<24} enabled={} last={} {}",
                    s.id,
                    s.kind,
                    s.name,
                    s.enabled,
                    s.last_status.as_deref().unwrap_or("-"),
                    s.last_sync_at
                        .as_deref()
                        .unwrap_or_else(|| tr("never", "jamais"))
                );
            }
        }
        SourceCmd::Remove { id } => match manage::remove(&pool, &cfg.paths.data_dir, id).await {
            Ok((name, items)) => {
                db::notify_refresh(&pool).await;
                println!(
                    "{}",
                    tr!(
                        "source removed: {name} (#{id}), with {}",
                        "source supprimée : {name} (#{id}), avec {}",
                        plural(
                            items,
                            "imported item",
                            "imported items",
                            "élément importé",
                            "éléments importés"
                        )
                    )
                );
            }
            Err(SourceError::NotFound) => bail!(tr!(
                "source {id} not found (helvyx source list)",
                "source {id} introuvable (helvyx source list)"
            )),
            Err(e) => bail!("{e}"),
        },
        SourceCmd::Kinds => {
            for (kind, description) in helvyx_ingest::kinds() {
                println!("{kind:<10} {description}");
            }
        }
    }
    Ok(())
}

async fn sync(source: Option<i64>, quiet: bool) -> Result<()> {
    let cfg = Arc::new(Config::load()?);
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    let (tx, _) = broadcast::channel(16);
    let notifier = notifier_for(&cfg, &pool).await;
    let engine = Engine::new(cfg.clone(), pool.clone(), notifier, tx);

    let outcomes = if let Some(id) = source {
        let s: Source = sqlx::query_as("SELECT * FROM sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&pool)
            .await?
            .with_context(|| tr!("source {id} not found", "source {id} introuvable"))?;
        let guard = engine.lock_sync().await.context(tr(
            "sync lock unavailable",
            "verrou de synchronisation indisponible",
        ))?;
        let outcomes = engine
            .sync_sources_locked(&guard, std::slice::from_ref(&s))
            .await;
        outcomes.into_iter().map(|o| (s.name.clone(), o)).collect()
    } else {
        // A manual full sync counts for the schedule like an automatic one.
        let _ = helvyx_core::schedule::mark_full_sync(&pool, chrono::Utc::now()).await;
        engine.sync_all().await
    };
    // Empty: no source, or the sync could not start. A failed source counts, its status changed.
    if !outcomes.is_empty() {
        db::notify_refresh(&pool).await;
    }

    for (name, o) in outcomes {
        if quiet {
            println!(
                "{name}: +{} ~{} ={} !{}",
                o.new, o.updated, o.skipped, o.failed
            );
        } else {
            let err = o
                .error
                .map(|e| tr!(" error={e}", " erreur={e}"))
                .unwrap_or_default();
            let warn = o.warning.map(|w| format!("\n  ! {w}")).unwrap_or_default();
            println!(
                "{}",
                tr!(
                    "{name}: new={} updated={} unchanged={} failed={}{err}{warn}",
                    "{name}: nouveaux={} mis à jour={} inchangés={} échecs={}{err}{warn}",
                    o.new,
                    o.updated,
                    o.skipped,
                    o.failed
                )
            );
        }
    }
    Ok(())
}

/// Notifier with the runtime settings saved from the UI applied.
async fn notifier_for(cfg: &Config, pool: &sqlx::PgPool) -> Notifier {
    let notifier = Notifier::from_config(cfg);
    match helvyx_core::notifications::load_settings(pool, &cfg.notifications).await {
        Ok(s) => notifier.apply_settings(&s),
        Err(e) => tracing::warn!("loading notification settings failed: {e}"),
    }
    notifier
}

async fn agent(cmd: AgentCmd) -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    match cmd {
        AgentCmd::Token => {
            let token = helvyx_core::auth::create_agent_token(&pool).await?;
            println!("{token}");
            eprintln!(
                "{}",
                tr(
                    "Agent token (read-only). Copy it now: it will not be shown again.",
                    "Jeton agent (lecture seule). Copie-le maintenant : il ne sera plus affiché."
                )
            );
        }
        AgentCmd::Revoke => {
            let n = helvyx_core::auth::revoke_agent_tokens(&pool).await?;
            println!(
                "{}",
                plural(
                    n as i64,
                    "agent token revoked",
                    "agent tokens revoked",
                    "jeton agent révoqué",
                    "jetons agent révoqués"
                )
            );
        }
    }
    Ok(())
}

async fn notify(cmd: NotifyCmd) -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    let notifier = notifier_for(&cfg, &pool).await;
    let base = cfg.server.base_url.clone();
    match cmd {
        NotifyCmd::Test => {
            if !notifier.ntfy_configured() && !notifier.config().desktop {
                bail!(tr!(
                    "no channel configured: set ntfy_topic in {}",
                    "aucun canal configuré : définis ntfy_topic dans {}",
                    Config::config_path().display()
                ));
            }
            let notice = helvyx_ingest::test_notice(&base);
            let (id, delivery) = helvyx_ingest::send_now(&pool, &notifier, "test", &notice).await?;
            println!(
                "{}",
                tr!(
                    "✓ notification #{id} sent via: {}",
                    "✓ notification #{id} envoyée via : {}",
                    delivery.channels.join(", ")
                )
            );
            for e in delivery.errors {
                println!("  ! {e}");
            }
            if notifier.ntfy_configured() {
                let ncfg = notifier.config();
                let url = ncfg.ntfy_url.trim_end_matches('/');
                let has_token = notifier.ntfy_token_set();
                let set = if has_token {
                    tr("yes", "oui")
                } else {
                    tr("no", "non")
                };
                println!("  ntfy: {url} ({})", tr!("token: {set}", "jeton : {set}"));
            }
        }
        NotifyCmd::Send { title, body, quiet } => {
            let (priority, tag) = if quiet {
                (2, "white_check_mark")
            } else {
                (4, "warning")
            };
            let notice = helvyx_notify::Notice::new(title, body)
                .priority(priority)
                .tag(tag);
            let (id, delivery) =
                helvyx_ingest::send_now(&pool, &notifier, "alert", &notice).await?;
            if delivery.channels.is_empty() {
                bail!(tr!(
                    "notification #{id} not sent: {}",
                    "notification #{id} non envoyée : {}",
                    delivery.errors.join(tr("; ", " ; "))
                ));
            }
            println!(
                "{}",
                tr!(
                    "✓ notification #{id} sent via: {}",
                    "✓ notification #{id} envoyée via : {}",
                    delivery.channels.join(", ")
                )
            );
        }
        NotifyCmd::Digest => match helvyx_ingest::send_digest_now(&pool, &notifier, &base).await? {
            Some((id, delivery)) => {
                println!(
                    "{}",
                    tr!(
                        "✓ digest #{id} sent via: {}",
                        "✓ résumé #{id} envoyé via : {}",
                        delivery.channels.join(", ")
                    )
                );
            }
            None => println!(
                "{}",
                tr(
                    "nothing today: no due dates, overdue tasks, or events",
                    "rien aujourd'hui : pas d'échéance, de retard ni d'événement"
                )
            ),
        },
        NotifyCmd::History { limit } => {
            type HistoryRow = (i64, String, String, String, Stamp, Option<String>);
            let rows: Vec<HistoryRow> = sqlx::query_as(
                "SELECT id, kind, status, title, COALESCE(sent_at, created_at), error
                 FROM notifications ORDER BY id DESC LIMIT $1",
            )
            .bind(limit.clamp(1, 500))
            .fetch_all(&pool)
            .await?;
            if rows.is_empty() {
                println!("{}", tr("no notifications", "aucune notification"));
            }
            for (id, kind, status, title, at, error) in rows {
                println!("#{id:<5} {at:<20} {kind:<8} {status:<8} {title}");
                if let Some(e) = error {
                    println!("       ! {e}");
                }
            }
        }
    }
    Ok(())
}

async fn doctor(json: bool) -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let pool = db::connect(&cfg).await?;
    let mut report = helvyx_core::readiness::check(&cfg, &pool).await;
    let health = helvyx_core::health::report(&cfg, &pool, chrono::Utc::now()).await;
    if !helvyx_ingest::sources::pdf_text::installed() {
        report.warnings += 1;
        report.checks.push(helvyx_core::readiness::Check {
            id: "pdf_text",
            label: tr("PDF search", "Recherche PDF"),
            status: helvyx_core::readiness::Status::Warn,
            detail: tr(
                "pdftotext is not installed: PDF files are found by their title only",
                "pdftotext n'est pas installé : les PDF sont trouvés par leur titre seulement",
            )
            .into(),
            action: Some(
                tr(
                    "Install poppler-utils (Debian, Ubuntu) or poppler (Arch). The next syncs read the files.",
                    "Installer poppler-utils (Debian, Ubuntu) ou poppler (Arch). Les prochaines synchros lisent les fichiers.",
                )
                .into(),
            ),
        });
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&health)?);
        return Ok(());
    }

    println!(
        "{}",
        tr!(
            "helvyx {} — status\n  config {}  |  data {}\n",
            "helvyx {} — état\n  config {}  |  données {}\n",
            helvyx_core::app_version(),
            Config::config_path().display(),
            cfg.paths.data_dir.display()
        )
    );
    println!("{}", tr!("Status: {}", "État : {}", health.summary));
    for problem in &health.problems {
        let mark = match problem.level {
            helvyx_core::health::Level::Error => '✗',
            helvyx_core::health::Level::Warning => '!',
        };
        println!("  {mark} {}", problem.title);
        println!("      {} → {}", problem.detail, problem.action);
    }
    println!();

    for check in &report.checks {
        let mark = match check.status {
            helvyx_core::readiness::Status::Ok => '✓',
            helvyx_core::readiness::Status::Warn => '!',
            helvyx_core::readiness::Status::Missing => '✗',
        };
        println!("  {mark} {:<20} {}", check.label, check.detail);
        if let Some(action) = &check.action {
            println!("      → {action}");
        }
    }

    println!(
        "{}",
        tr!(
            "\n{} ready, {} to check, {} missing.",
            "\n{} prêt(s), {} à vérifier, {} manquant(s).",
            report.ok,
            report.warnings,
            report.missing
        )
    );
    if report.android_ready {
        println!(
            "{}",
            tr(
                "Phone: ready — run `helvyx connect` for the link and QR code.",
                "Téléphone : prêt — lance `helvyx connect` pour le lien et le QR code."
            )
        );
    } else {
        println!(
            "{}",
            tr(
                "Phone: not ready yet — see docs/guides/ANDROID.md.",
                "Téléphone : pas encore prêt — voir docs/guides/ANDROID.md."
            )
        );
    }
    Ok(())
}

async fn connect() -> Result<()> {
    let cfg = Config::load()?;
    helvyx_core::lang::set_default(cfg.lang);
    let base = cfg.server.base_url.trim_end_matches('/');
    let https = base.starts_with("https://");
    let port = cfg.server.port;
    let conf = Config::config_path();
    let ntfy = cfg.notifications.ntfy_url.trim_end_matches('/');
    let topic = cfg.notifications.ntfy_topic.trim();

    println!(
        "{}",
        tr(
            "Helvyx — connect a phone\n",
            "Helvyx — connecter un téléphone\n"
        )
    );

    println!(
        "{}",
        tr(
            "PART 1 — ON THE COMPUTER (once)",
            "PARTIE 1 — SUR L'ORDINATEUR (une seule fois)"
        )
    );
    if https {
        println!(
            "{}",
            tr!("  ✓ HTTPS ready: {base}\n", "  ✓ HTTPS prêt : {base}\n")
        );
    } else {
        println!(
            "{}",
            tr(
                "  ✗ No HTTPS yet: the PWA cannot be installed.\n",
                "  ✗ Pas encore de HTTPS : la PWA ne peut pas s'installer.\n"
            )
        );
        println!(
            "{}",
            tr("    a) install Tailscale:", "    a) installe Tailscale :")
        );
        println!("         curl -fsSL https://tailscale.com/install.sh | sh");
        println!("         sudo tailscale up");
        println!("         sudo tailscale serve --bg {port}");
        println!(
            "{}",
            tr(
                "    b) note the displayed URL (https://….ts.net) and set it in",
                "    b) note l'URL affichée (https://….ts.net) et déclare-la dans"
            )
        );
        println!("       {}:", conf.display());
        println!("         [server]");
        println!("         base_url = \"https://….ts.net\"");
        println!("         secure_cookies = true");
        println!(
            "{}",
            tr(
                "    c) restart: systemctl --user restart helvyx",
                "    c) redémarre : systemctl --user restart helvyx"
            )
        );
        println!(
            "{}",
            tr(
                "       (on the Pi: sudo systemctl restart helvyx)\n",
                "       (sur le Pi : sudo systemctl restart helvyx)\n"
            )
        );
    }

    if topic.is_empty() {
        let suggestion = format!("helvyx-{}", random_hex(12));
        println!(
            "{}",
            tr(
                "  ✗ No ntfy topic: the phone will receive nothing.\n",
                "  ✗ Aucun sujet ntfy : le téléphone ne recevra rien.\n"
            )
        );
        println!(
            "{}",
            tr(
                "    a) generate a long, hard-to-guess topic:",
                "    a) génère un sujet long et imprévisible :"
            )
        );
        println!(
            "{}",
            tr!(
                "         openssl rand -hex 12     (example: {suggestion})\n    b) in {}:",
                "         openssl rand -hex 12     (exemple : {suggestion})\n    b) dans {} :",
                conf.display()
            )
        );
        println!("         [notifications]");
        println!("         ntfy_url = \"https://ntfy.sh\"");
        println!("         ntfy_topic = \"{suggestion}\"");
        println!(
            "{}",
            tr(
                "    c) restart the service, then test:",
                "    c) redémarre le service, puis teste :"
            )
        );
        println!("         curl -d \"test helvyx\" {ntfy}/{suggestion}\n");
    } else {
        println!(
            "{}",
            tr!(
                "  ✓ ntfy ready: topic “{topic}”",
                "  ✓ ntfy prêt : sujet « {topic} »"
            )
        );
        println!("    {ntfy}/{topic}\n");
    }

    println!(
        "{}",
        tr(
            "PART 2 — ON THE ANDROID PHONE (once)",
            "PARTIE 2 — SUR LE TÉLÉPHONE ANDROID (une seule fois)"
        )
    );
    println!(
        "{}",
        tr(
            "  1. Install the “Tailscale” app (Play Store), sign in with the",
            "  1. Installe l'app « Tailscale » (Play Store), connecte-toi avec le"
        )
    );
    println!(
        "{}",
        tr(
            "     SAME account as on the computer, and turn on the VPN.",
            "     MÊME compte que sur l'ordinateur, active le VPN."
        )
    );
    println!(
        "{}",
        tr(
            "     Without it, an https://….ts.net URL does not respond.",
            "     Sans elle, une URL https://….ts.net ne répond pas."
        )
    );
    if topic.is_empty() {
        println!(
            "{}",
            tr(
                "  2. Install the “ntfy” app (Play Store or F-Droid) and subscribe",
                "  2. Installe l'app « ntfy » (Play Store ou F-Droid) et abonne-toi"
            )
        );
        println!(
            "{}",
            tr(
                "     to the topic set in part 1 (“Subscribe to topic” button).",
                "     au sujet défini en partie 1 (bouton « Subscribe to topic »)."
            )
        );
    } else {
        println!(
            "{}",
            tr(
                "  2. Install the “ntfy” app (Play Store or F-Droid),",
                "  2. Installe l'app « ntfy » (Play Store ou F-Droid),"
            )
        );
        println!("     “Subscribe to topic” → {topic}");
    }
    println!(
        "{}",
        tr(
            "     Allow notifications and turn off battery optimization",
            "     Autorise les notifications et désactive l'optimisation de"
        )
    );
    println!(
        "{}",
        tr(
            "     for ntfy (otherwise reminders arrive late).",
            "     batterie pour ntfy (sinon les rappels arrivent en retard)."
        )
    );

    if https {
        println!(
            "{}",
            tr!(
                "  3. Open {base} in Chrome, sign in,",
                "  3. Ouvre {base} dans Chrome, connecte-toi,"
            )
        );
        println!(
            "{}",
            tr(
                "     menu ⋮ → “Install app”.",
                "     menu ⋮ → « Installer l'application »."
            )
        );
        println!();
        let code = qrcode::QrCode::new(base.as_bytes())?;
        let qr = code
            .render::<qrcode::render::unicode::Dense1x2>()
            .dark_color(qrcode::render::unicode::Dense1x2::Light)
            .light_color(qrcode::render::unicode::Dense1x2::Dark)
            .build();
        println!("{qr}");
    } else {
        println!(
            "{}",
            tr(
                "  3. Once part 1 is done, open the HTTPS URL in Chrome,",
                "  3. Une fois la partie 1 terminée, ouvre l'URL https dans Chrome,"
            )
        );
        println!(
            "{}",
            tr(
                "     sign in, then menu ⋮ → “Install app”.",
                "     connecte-toi, puis menu ⋮ → « Installer l'application »."
            )
        );
    }
    println!(
        "{}",
        tr(
            "  4. Calendar: Calendar app → “Add calendar →",
            "  4. Calendrier : app Calendrier → « Ajouter un calendrier →"
        )
    );
    println!(
        "{}",
        tr("     From URL” → paste:", "     Depuis une URL » → colle :")
    );
    println!("     {base}/cal/{}/helvyx.ics", cfg.calendar.token);
    println!(
        "{}",
        tr(
            "  5. Test: Settings → “Send a test” in Helvyx, then turn off",
            "  5. Teste : Réglages → « Envoyer un test » dans Helvyx, puis coupe"
        )
    );
    println!(
        "{}",
        tr(
            "     Wi-Fi and reopen the app (the shell opens offline).\n",
            "     le Wi-Fi et rouvre l'app (la coquille s'ouvre hors ligne).\n"
        )
    );

    println!(
        "{}",
        tr(
            "PART 3 — TERMUX (optional, for the terminal)",
            "PARTIE 3 — TERMUX (optionnel, pour le terminal)"
        )
    );
    println!("  pkg install curl");
    println!("  curl -fsS {base}/healthz");
    let topic = if topic.is_empty() {
        tr("<topic>", "<sujet>")
    } else {
        topic
    };
    println!(
        "  curl -s {ntfy}/{topic}/json        # {}",
        tr("live notifications", "notifications en direct")
    );
    println!("  termux-open-url {base}");
    println!();
    println!(
        "{}",
        tr(
            "Daily app: the installed PWA (no APK yet).",
            "Application du quotidien : la PWA installée (pas encore d'APK)."
        )
    );
    println!(
        "{}",
        tr(
            "Full guide and troubleshooting: docs/guides/ANDROID.md",
            "Guide complet et dépannage : docs/guides/ANDROID.md"
        )
    );
    Ok(())
}

/// 12 random bytes as hex, read from the OS. Used only to suggest a topic.
fn random_hex(bytes: usize) -> String {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    match std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)) {
        Ok(()) => buf.iter().map(|b| format!("{b:02x}")).collect(),
        Err(_) => "a-changer".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Cli, read_password_line};
    use clap::Parser;

    #[test]
    fn a_new_password_is_never_a_command_line_argument() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(["helvyx", "user", "passwd"].iter().chain(args)).is_ok()
        };
        assert!(parse(&["ana"]));
        assert!(parse(&["ana", "--password-stdin"]));
        assert!(!parse(&["ana", "new-password"]));
        assert!(!parse(&["ana", "--password", "new-password"]));
        assert!(!parse(&[]));
    }

    #[test]
    fn stdin_line_keeps_the_password_and_drops_only_the_line_ending() {
        assert_eq!(
            read_password_line(&b"secret-pass\n"[..]).unwrap(),
            "secret-pass"
        );
        assert_eq!(
            read_password_line(&b"secret-pass\r\n"[..]).unwrap(),
            "secret-pass"
        );
        assert_eq!(
            read_password_line(&b"secret-pass"[..]).unwrap(),
            "secret-pass"
        );
        assert_eq!(
            read_password_line(&b"my secret pass\n"[..]).unwrap(),
            "my secret pass"
        );
        assert_eq!(read_password_line(&b"abc\ndef\n"[..]).unwrap(), "abc");
        assert_eq!(read_password_line(&b""[..]).unwrap(), "");
    }
}
