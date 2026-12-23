//! GitHub and GitLab, read-only: the issues, pull requests and merge requests assigned to the
//! user. Only `GET` is ever sent, and no redirect is followed: the token stays on its server.

use anyhow::{Result, bail};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use std::time::Duration;

use super::caldav::is_loopback_http;
use super::ics::{client, describe, read_bounded};
use super::vault_tasks::end_of_day;
use super::{Fetched, IncomingItem, SourceFetcher};

pub(crate) const GITHUB_URL: &str = "https://api.github.com/";
pub(crate) const GITLAB_URL: &str = "https://gitlab.com/";

const MAX_BYTES: usize = 10_000_000;
const MAX_BODY_CHARS: usize = 20_000;

// shortcut: the 100 most recent of each list, follow the `Link` header if someone has more.
const GITHUB: &[(&str, &str)] = &[(
    "github:",
    "issues?filter=assigned&state=all&sort=updated&direction=desc&per_page=100",
)];
// Issues and merge requests have their own numbering: the same id can exist in both.
const GITLAB: &[(&str, &str)] = &[
    (
        "gitlab:issue:",
        "api/v4/issues?scope=assigned_to_me&state=all&order_by=updated_at&sort=desc&per_page=100",
    ),
    (
        "gitlab:mr:",
        "api/v4/merge_requests?scope=assigned_to_me&state=all&order_by=updated_at&sort=desc&per_page=100",
    ),
];

#[derive(Deserialize)]
struct ForgeCfg {
    url: String,
    /// The access token; the shared name of a secret (`dav_secret`).
    password: String,
    #[serde(default)]
    category: Option<String>,
}

pub struct Forge {
    kind: &'static str,
    label: &'static str,
    lists: &'static [(&'static str, &'static str)],
    base: Url,
    headers: HeaderMap,
    category: Option<String>,
    allow_private: bool,
    tz: Tz,
}

impl Forge {
    /// `kind` is `github` or `gitlab`.
    pub fn from_config(kind: &str, config: &str, tz: Tz, allow_private: bool) -> Result<Self> {
        // The error of serde could quote the token.
        let cfg: ForgeCfg = serde_json::from_str(config)
            .map_err(|_| anyhow::anyhow!("configuration de la source illisible"))?;
        let (kind, label, lists, header, value) = match kind {
            "github" => {
                let value = format!("Bearer {}", cfg.password);
                ("github", "GitHub", GITHUB, "authorization", value)
            }
            _ => ("gitlab", "GitLab", GITLAB, "private-token", cfg.password),
        };
        let base =
            Url::parse(&cfg.url).map_err(|_| anyhow::anyhow!("adresse du {label} invalide"))?;
        if base.scheme() != "https" && !is_loopback_http(&base) {
            bail!("adresse invalide : https:// est obligatoire pour envoyer un jeton");
        }
        let mut token = HeaderValue::from_str(&value)
            .map_err(|_| anyhow::anyhow!("configuration de la source illisible"))?;
        token.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(header, token);
        if kind == "github" {
            let json = HeaderValue::from_static("application/vnd.github+json");
            headers.insert(reqwest::header::ACCEPT, json);
        }
        Ok(Self {
            kind,
            label,
            lists,
            base,
            headers,
            category: cfg.category,
            allow_private,
            tz,
        })
    }

    async fn list(&self, http: &reqwest::Client, path: &str) -> Result<Vec<Entry>> {
        let label = self.label;
        let resp = http
            .get(self.base.join(path)?)
            .headers(self.headers.clone())
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("{label} injoignable : {}", describe(&e)))?;
        let status = resp.status();
        if status.is_redirection() {
            bail!("{label} : redirection refusée");
        }
        // GitHub says 403 when too many requests were made, which is not a refused token.
        let exhausted = resp
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|left| left == "0");
        if status == StatusCode::FORBIDDEN && exhausted {
            bail!("{label} a répondu {}", StatusCode::TOO_MANY_REQUESTS);
        }
        if status != StatusCode::OK {
            bail!("{label} a répondu {status}");
        }
        let bytes = read_bounded(resp, MAX_BYTES, label).await?;
        serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("réponse du serveur {label} illisible"))
    }

    fn item(&self, prefix: &str, entry: Entry) -> IncomingItem {
        let request = entry.pull_request.is_some() || prefix == "gitlab:mr:";
        let number = entry.number.or(entry.iid).unwrap_or_default();
        let reference = match (entry.references, entry.repository) {
            (Some(r), _) => r.full,
            (_, Some(r)) => format!("{}#{number}", r.full_name),
            _ => format!("#{number}"),
        };
        // `group/project#12`: the project is enough in a title.
        let short = reference.rsplit('/').next().unwrap_or_default();
        let title = format!("{short} {}", entry.title);
        let mut item = IncomingItem::new(format!("{prefix}{}", entry.id), "task", title.trim());
        let what = match (request, self.kind) {
            (false, _) => "Ticket",
            (true, "github") => "Pull request",
            (true, _) => "Merge request",
        };
        item.summary = Some(format!("{what} {reference}"));
        item.body_md = entry
            .body
            .or(entry.description)
            .filter(|b| !b.trim().is_empty())
            .map(|b| b.chars().take(MAX_BODY_CHARS).collect());
        item.url = entry
            .html_url
            .or(entry.web_url)
            .filter(|url| url.starts_with("https://"));
        item.author = entry
            .user
            .or(entry.author)
            .and_then(|u| u.login.or(u.username));
        item.category = self.category.clone();
        item.labels = entry
            .labels
            .into_iter()
            .filter_map(|label| match label {
                Label::Text(name) => Some(name),
                Label::Object { name } => name,
            })
            .collect();
        let milestone = entry.milestone.unwrap_or_default();
        item.due_at = entry
            .due_date
            .or(milestone.due_date)
            // GitHub stores the day as an instant during that day in UTC.
            .or(milestone.due_on.map(|at| at.date_naive()))
            .and_then(|day| end_of_day(day, self.tz));
        item.all_day = item.due_at.is_some();
        item.done = matches!(entry.state.as_str(), "closed" | "merged");
        // Read at the next sync: a task reopened in Helvyx is not finished twice.
        item.raw = Some(serde_json::json!({ "done": item.done }).to_string());
        item
    }
}

/// An issue or a request, as GitHub or GitLab writes it.
#[derive(Deserialize)]
struct Entry {
    id: i64,
    title: String,
    state: String,
    number: Option<i64>,
    iid: Option<i64>,
    body: Option<String>,
    description: Option<String>,
    html_url: Option<String>,
    web_url: Option<String>,
    user: Option<Person>,
    author: Option<Person>,
    #[serde(default)]
    labels: Vec<Label>,
    due_date: Option<NaiveDate>,
    milestone: Option<Milestone>,
    repository: Option<Repository>,
    references: Option<References>,
    pull_request: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Person {
    login: Option<String>,
    username: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Label {
    Text(String),
    Object { name: Option<String> },
}

#[derive(Deserialize, Default)]
struct Milestone {
    due_on: Option<DateTime<Utc>>,
    due_date: Option<NaiveDate>,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

#[derive(Deserialize)]
struct References {
    full: String,
}

#[async_trait::async_trait]
impl SourceFetcher for Forge {
    fn kind(&self) -> &'static str {
        self.kind
    }

    async fn fetch(&self) -> Result<Fetched> {
        let http = client(
            &self.base,
            self.allow_private,
            Duration::from_secs(30),
            reqwest::redirect::Policy::none(),
        )?;
        let mut items = Vec::new();
        for (prefix, path) in self.lists {
            let entries = self.list(&http, path).await?;
            items.extend(entries.into_iter().map(|entry| self.item(prefix, entry)));
        }
        Ok(Fetched {
            items: Some(items),
            complete: true,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::ics::fake;
    use super::*;

    const ZURICH: Tz = chrono_tz::Europe::Zurich;

    fn forge(kind: &str, base: &str) -> Forge {
        let config = serde_json::json!({"url": format!("{base}/"), "password": "test-jeton"});
        Forge::from_config(kind, &config.to_string(), ZURICH, true).unwrap()
    }

    const GITHUB_LIST: &str = r#"[
        {"id":11,"number":7,"title":"Corriger la page","state":"open","body":"Détail","body_text":null,
         "html_url":"https://github.com/o/app/issues/7","user":{"login":"alice"},
         "labels":[{"name":"bug"},"aide",{"name":null}],
         "milestone":{"title":"v1","due_on":"2026-10-25T07:00:00Z"},
         "repository":{"full_name":"o/app"}},
        {"id":12,"number":8,"title":"Une branche","state":"closed","body":null,
         "html_url":"javascript:alert(1)","user":null,"labels":[],"milestone":null,
         "repository":{"full_name":"o/app"},"pull_request":{"url":"x"}}]"#;

    #[tokio::test]
    async fn github_issues_and_pull_requests_become_tasks() {
        let (base, seen) = fake::server(vec![fake::http("200 OK", GITHUB_LIST)]);
        let items = forge("github", &base).fetch().await.unwrap().items.unwrap();
        let (issue, request) = (&items[0], &items[1]);
        assert_eq!(
            (
                issue.external_id.as_str(),
                issue.kind.as_str(),
                issue.title.as_str()
            ),
            ("github:11", "task", "app#7 Corriger la page")
        );
        assert_eq!(issue.summary.as_deref(), Some("Ticket o/app#7"));
        assert_eq!(issue.labels, ["bug", "aide"]);
        assert_eq!(issue.author.as_deref(), Some("alice"));
        assert_eq!(
            issue.url.as_deref(),
            Some("https://github.com/o/app/issues/7")
        );
        // The end of the day in Zurich, on the day the clocks go back.
        assert_eq!(
            issue.due_at.unwrap().to_rfc3339(),
            "2026-10-25T22:59:00+00:00"
        );
        assert!(issue.all_day && !issue.done);
        assert_eq!(request.summary.as_deref(), Some("Pull request o/app#8"));
        assert_eq!(request.raw.as_deref(), Some(r#"{"done":true}"#));
        assert!(request.done && request.due_at.is_none() && request.url.is_none());

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with("GET /issues?filter=assigned&state=all"));
        assert!(seen[0].contains("authorization: Bearer test-jeton")); // verify-pr: ignore
        assert!(!format!("{items:?}").contains("test-jeton"));
    }

    #[tokio::test]
    async fn gitlab_reads_issues_then_merge_requests() {
        let issues = r#"[{"id":5,"iid":2,"title":"Écrire","state":"opened","description":"D",
            "web_url":"https://git.example.ch/g/s/p/-/issues/2","author":{"username":"bob"},"labels":["doc"],
            "due_date":"2026-03-29","milestone":{"due_date":"2026-04-30"},"references":{"full":"g/s/p#2"}}]"#;
        let requests = r#"[{"id":5,"iid":9,"title":"Fusion","state":"merged","description":null,
            "web_url":"https://git.example.ch/g/s/p/-/merge_requests/9","author":{"username":"bob"},"labels":[],
            "milestone":{"due_date":"2026-04-30"},"references":{"full":"g/s/p!9"}}]"#;
        let (base, seen) = fake::server(vec![
            fake::http("200 OK", issues),
            fake::http("200 OK", requests),
        ]);
        let items = forge("gitlab", &format!("{base}/sub"))
            .fetch()
            .await
            .unwrap()
            .items
            .unwrap();
        let ids: Vec<_> = items
            .iter()
            .map(|i| (i.external_id.as_str(), i.title.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("gitlab:issue:5", "p#2 Écrire"),
                ("gitlab:mr:5", "p!9 Fusion")
            ]
        );
        assert_eq!(
            items[0].due_at.unwrap().to_rfc3339(),
            "2026-03-29T21:59:00+00:00"
        );
        assert_eq!(
            items[1].due_at.unwrap().to_rfc3339(),
            "2026-04-30T21:59:00+00:00"
        );
        assert_eq!(
            items.iter().map(|i| i.done).collect::<Vec<_>>(),
            [false, true]
        );
        let seen = seen.lock().unwrap();
        assert!(seen[0].starts_with("GET /sub/api/v4/issues?scope=assigned_to_me&"));
        assert!(seen[1].starts_with("GET /sub/api/v4/merge_requests?scope=assigned_to_me&"));
        assert!(seen.iter().all(|r| r.contains("private-token: test-jeton")));
    }

    #[tokio::test]
    async fn refusals_are_explained_and_the_token_stays_home() {
        let (other, other_seen) = fake::server(vec![fake::http("200 OK", "[]")]);
        let moved = format!(
            "HTTP/1.1 302 Found\r\nLocation: {other}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let limited = fake::http("403 Forbidden\r\nx-ratelimit-remaining: 0", "");
        for kind in ["github", "gitlab"] {
            for (reply, code, words) in [
                (fake::http("401 Unauthorized", ""), "http_auth", "jeton"),
                (fake::http("403 Forbidden", ""), "http_auth", "jeton"),
                (limited.clone(), "http_busy", "attendre"),
                (moved.clone(), "redirect", ""),
                (fake::http("200 OK", "<html>"), "bad_answer", ""),
                (fake::http("200 OK", r#"{"message":"x"}"#), "bad_answer", ""),
            ] {
                let (base, _) = fake::server(vec![reply]);
                let error = forge(kind, &base).fetch().await.unwrap_err().to_string();
                let shown = helvyx_core::syncerr::explain(kind, &error);
                assert_eq!(shown.code, code, "{error}");
                let text = format!("{} {}", shown.message, shown.action);
                assert!(text.contains(words), "{text}");
                assert!(!error.contains("test-jeton"));
            }
        }
        assert!(other_seen.lock().unwrap().is_empty());
        // A private address needs the setting, and plain HTTP never carries a token.
        let (base, seen) = fake::server(vec![fake::http("200 OK", "[]")]);
        let mut guarded = forge("gitlab", &base);
        guarded.allow_private = false;
        assert!(guarded.fetch().await.is_err());
        assert!(seen.lock().unwrap().is_empty());
        let plain = r#"{"url":"http://git.example.ch/","password":"test-jeton"}"#;
        let error = Forge::from_config("gitlab", plain, ZURICH, true)
            .err()
            .unwrap();
        assert!(!error.to_string().contains("test-jeton"));
    }
}
