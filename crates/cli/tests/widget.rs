//! `helvyx widget` as a bar runs it: the real program against a small local server.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOKEN: &str = "test-widget-token";

struct Server {
    port: u16,
    /// The head of each request received.
    seen: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(answer: impl Fn(&str, &mut TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut head = Vec::new();
                let mut buffer = [0; 1024];
                while !head.windows(4).any(|end| end == b"\r\n\r\n") {
                    match stream.read(&mut buffer) {
                        Ok(n) if n > 0 => head.extend_from_slice(&buffer[..n]),
                        _ => break,
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                log.lock().unwrap().push(head.clone());
                answer(&head, &mut stream);
            }
        });
        Self { port, seen }
    }

    /// The same answer to every request.
    fn fixed(status: &'static str, body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        Self::start(move |_, stream| reply(stream, status, &body))
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

/// The client may close first: that is not an error of the test.
fn reply(stream: &mut TcpStream, status: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body));
}

/// A folder of this test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("helvyx-widget-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn conf(&self, text: &str) -> PathBuf {
        let path = self.0.join("widget.conf");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let mut file = options.open(&path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The program with an empty environment, so nothing of this computer is read.
fn widget(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_helvyx"));
    command
        .env_clear()
        .env("HOME", "/nonexistent")
        .env("TZ", "Europe/Zurich")
        .arg("widget")
        .args(args);
    command
}

fn at(url: &str, args: &[&str]) -> Command {
    let mut command = widget(args);
    command
        .env("HELVYX_WIDGET_URL", url)
        .env("HELVYX_WIDGET_TOKEN", TOKEN);
    command
}

/// What it printed. Every state is an exit code 0, and neither the address nor the token shows.
fn printed(command: &mut Command) -> String {
    // The loudest logs: they must not reach the output either.
    let Output {
        status,
        stdout,
        stderr,
    } = command.env("RUST_LOG", "trace").output().unwrap();
    let (out, err) = (
        String::from_utf8(stdout).unwrap(),
        String::from_utf8_lossy(&stderr),
    );
    assert!(status.success(), "{err}");
    for secret in [TOKEN, "127.0.0.1", "example.org"] {
        assert!(!out.contains(secret) && !err.contains(secret), "{out}{err}");
    }
    assert_eq!(err, "");
    out
}

fn json(command: &mut Command) -> Value {
    serde_json::from_str(&printed(command)).unwrap()
}

#[test]
fn the_token_goes_to_the_hub_only_whatever_the_proxy_variables_say() {
    let (hub, proxy) = (Server::fixed("200 OK", "[]"), Server::fixed("200 OK", "[]"));
    let run = |url: &str| {
        let mut command = at(url, &["--panel"]);
        for name in [
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
        ] {
            command.env(name, proxy.url());
        }
        json(&mut command)
    };
    assert_eq!(run(&hub.url())["state"], "empty");
    let seen = hub.seen();
    let paths: Vec<_> = seen
        .iter()
        .map(|head| head.split([' ', '?']).nth(1).unwrap())
        .collect();
    assert_eq!(paths, ["/api/tasks", "/api/events", "/api/events/past"]);
    for head in &seen {
        assert!(head.starts_with("GET "), "{head}");
        assert!(head.contains(&format!("Bearer {TOKEN}\r\n")), "{head}");
    }
    // Not a TLS server: only the proxy matters.
    assert_eq!(
        run(&hub.url().replace("http:", "https:"))["state"],
        "offline"
    );
    assert_eq!(proxy.seen(), [""; 0]);
}

#[test]
fn a_redirect_is_not_followed() {
    let other = Server::fixed("200 OK", "[]");
    let to = other.url();
    let hub = Server::start(move |_, stream| {
        reply(
            stream,
            &format!("302 Found\r\nLocation: {to}/api/tasks"),
            b"",
        )
    });
    let data = json(&mut at(&hub.url(), &["--panel"]));
    assert_eq!(data["message"], "The server answered 302.");
    assert_eq!((hub.seen().len(), other.seen().len()), (1, 0));
}

#[test]
fn a_file_that_others_can_read_is_refused() {
    let hub = Server::fixed("200 OK", "[]");
    let folder = Folder::new("mode");
    let path = folder.conf(&format!("url = {}\ntoken = {TOKEN}\n", hub.url()));
    let mut command = widget(&[]);
    command.env("HELVYX_WIDGET_CONFIG", &path);
    for (mode, class) in [
        (0o600, "empty"),
        (0o640, "config"),
        (0o604, "config"),
        (0o620, "config"),
    ] {
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(json(&mut command)["class"], class, "{mode:o}");
    }
    assert_eq!(hub.seen().len(), 2, "only the good mode asks the server");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(json(&mut command)["class"], "config");
}

#[test]
fn the_file_gives_the_address_the_token_and_the_language() {
    let hub = Server::fixed("200 OK", "[]");
    // A BOM, a comment, a slash at the end; found in the usual folder.
    let folder = Folder::new("file");
    std::fs::create_dir_all(folder.0.join(".config/helvyx")).unwrap();
    let path = folder.conf(&format!(
        "\u{feff}url = {}/\r\n# token = no\r\ntoken = {TOKEN}\r\nlang = fr\r\n",
        hub.url()
    ));
    std::fs::rename(path, folder.0.join(".config/helvyx/widget.conf")).unwrap();
    let data = json(widget(&[]).env("HOME", &folder.0));
    assert_eq!(
        data,
        json!({"text": "Rien de prévu", "class": "empty", "tooltip": "<b>Aujourd’hui</b>\nRien de prévu"})
    );
    assert!(hub.seen()[0].starts_with("GET /api/tasks?view=active "));
    // Without `lang`: English. HELVYX_LANG is the setting of the whole program and wins.
    assert_eq!(json(&mut at(&hub.url(), &[]))["text"], "Nothing planned");
    let mut french = at(&hub.url(), &[]);
    assert_eq!(
        json(french.env("HELVYX_LANG", "fr"))["text"],
        "Rien de prévu"
    );
    // The language of the file counts with both variables too; without a safe file, English.
    let path = folder.conf("lang = fr\n");
    let mut both = at(&hub.url(), &[]);
    both.env("HELVYX_WIDGET_CONFIG", &path);
    assert_eq!(json(&mut both)["text"], "Rien de prévu");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(json(&mut both)["text"], "Nothing planned");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        json(both.env("HELVYX_LANG", "en"))["text"],
        "Nothing planned"
    );
    for text in [
        "",
        "url = example.org\ntoken = x",
        "url = https://\ntoken = x",
        "url = https://example.org",
    ] {
        let path = folder.conf(text);
        let data = json(widget(&[]).env("HELVYX_WIDGET_CONFIG", path));
        assert_eq!(data["class"], "config", "{text}");
    }
}

#[test]
fn an_answer_over_8_mb_is_refused() {
    let list = |size: usize| {
        let mut body = vec![b' '; size];
        (body[0], body[size - 1]) = (b'[', b']');
        body
    };
    let fits = Server::fixed("200 OK", list(8_000_000));
    assert_eq!(json(&mut at(&fits.url(), &[]))["class"], "empty");
    let large = Server::fixed("200 OK", list(8_000_001));
    assert_eq!(json(&mut at(&large.url(), &[]))["class"], "offline");
}

#[test]
fn a_slow_server_is_left_after_8_seconds() {
    // One byte at a time: each one is quick, the answer never ends.
    let hub = Server::start(|_, stream| {
        reply(stream, "200 OK", b"[");
        while stream.write_all(b" ").is_ok() {
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let start = Instant::now();
    assert_eq!(json(&mut at(&hub.url(), &[]))["class"], "offline");
    let spent = start.elapsed().as_secs_f32();
    assert!((7.5..12.0).contains(&spent), "{spent} s");
}

#[test]
fn a_refused_token_and_a_bad_answer_are_states() {
    for (status, body, class) in [
        ("401 Unauthorized", "{}", "auth"),
        ("403 Forbidden", "{}", "auth"),
        ("500 Internal Server Error", "", "offline"),
        ("200 OK", "<html>", "offline"),
        ("200 OK", r#"{"error":"x"}"#, "offline"),
    ] {
        let hub = Server::fixed(status, body);
        assert_eq!(
            json(&mut at(&hub.url(), &[]))["class"],
            class,
            "{status} {body}"
        );
        assert_eq!(json(&mut at(&hub.url(), &["--panel"]))["state"], class);
    }
}

#[test]
fn swiftbar_gets_lines_and_the_hub_settings_are_not_read() {
    let hub = Server::fixed("200 OK", "[]");
    let folder = Folder::new("swiftbar");
    let broken = folder.conf("this is not toml");
    let mut command = at(&hub.url(), &[]);
    command
        .env("SWIFTBAR", "1")
        .env("HELVYX_CONFIG", broken)
        .env("HELVYX_DATABASE_URL", "postgres://nobody@127.0.0.1:1/none");
    let options = "| emojize=false symbolize=false";
    let lines =
        format!("Nothing planned {options}\n---\nToday {options}\nNothing planned {options}\n");
    assert_eq!(printed(&mut command), lines);
}

/// Also the data of scripts/widget/test_noctalia.lua, which runs this test and reads the lines
/// that start with `panel: `.
#[test]
fn the_noctalia_plugin_gets_a_day_and_a_problem() {
    let (long_ago, far) = ("2000-01-02T10:00:00Z", "2999-01-01T10:00:00Z");
    let tasks = json!([
        {"id": 7, "title": "<b>x</b>", "due_at": long_ago, "status": "open", "category": "School"},
        {"id": 8, "title": "kept", "due_at": long_ago, "status": "late"},
    ]);
    let events: Vec<_> = (100..132)
        .map(|id| {
            json!({"id": id, "title": format!("course {id}"), "occurrence_start": long_ago,
                   "occurrence_end": far, "all_day": true, "location": "Room"})
        })
        .collect();
    let hub = Server::start(move |head, stream| {
        let body = match head.split([' ', '?']).nth(1) {
            Some("/api/tasks") => tasks.to_string(),
            Some("/api/events") => json!(events).to_string(),
            _ => "[]".into(),
        };
        reply(stream, "200 OK", body.as_bytes())
    });
    let day = printed(&mut at(&hub.url(), &["--panel"]));
    let problem = printed(&mut widget(&["--panel"]));
    print!("\npanel: {day}panel: {problem}");
    let state = |text: &str| serde_json::from_str::<Value>(text).unwrap()["state"].clone();
    assert_eq!([state(&day), state(&problem)], ["late", "config"]);
}
