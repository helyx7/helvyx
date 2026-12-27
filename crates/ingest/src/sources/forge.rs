//! GitHub and GitLab, read-only: the issues, pull requests and merge requests assigned to the
//! user. Only `GET` is ever sent, and no redirect is followed: the token stays on its server.

use anyhow::{Result, bail};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use helvyx_core::lang::tr;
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

/// For all the pages of one list: a thousand GitHub entries take about 14 MB.
const MAX_BYTES: usize = 30_000_000;
const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 10;
const MAX_BODY_CHARS: usize = 20_000;

/// Prefix of the ids, address, pages read at most.
type List = (&'static str, &'static str, usize);

// Open entries first, all of them: an old one must not hide behind the closed ones. Then the last closed ones,
// to finish their tasks.
// shortcut: 100 closed entries of each list, read more pages if someone closes more between two syncs.
const GITHUB: &[List] = &[
    (
        "github:",
        "issues?filter=assigned&state=open&sort=updated&direction=desc&per_page=100",
        MAX_PAGES,
    ),
    (
        "github:",
        "issues?filter=assigned&state=closed&sort=updated&direction=desc&per_page=100",
        1,
    ),
];
// Issues and merge requests have their own numbering: the same id can exist in both.
const GITLAB: &[List] = &[
    (
        "gitlab:issue:",
        "api/v4/issues?scope=assigned_to_me&state=opened&order_by=updated_at&sort=desc&per_page=100",
        MAX_PAGES,
    ),
    (
        "gitlab:mr:",
        "api/v4/merge_requests?scope=assigned_to_me&state=opened&order_by=updated_at&sort=desc&per_page=100",
        MAX_PAGES,
    ),
    (
        "gitlab:issue:",
        "api/v4/issues?scope=assigned_to_me&state=closed&order_by=updated_at&sort=desc&per_page=100",
        1,
    ),
    (
        "gitlab:mr:",
        "api/v4/merge_requests?scope=assigned_to_me&state=merged&order_by=updated_at&sort=desc&per_page=100",
        1,
    ),
    (
        "gitlab:mr:",
        "api/v4/merge_requests?scope=assigned_to_me&state=closed&order_by=updated_at&sort=desc&per_page=100",
        1,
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
    lists: &'static [List],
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
        let cfg: ForgeCfg = serde_json::from_str(config).map_err(|_| {
            anyhow::anyhow!(tr(
                "unreadable source configuration",
                "configuration de la source illisible"
            ))
        })?;
        let (kind, label, lists, header, value) = match kind {
            "github" => {
                let value = format!("Bearer {}", cfg.password);
                ("github", "GitHub", GITHUB, "authorization", value)
            }
            _ => ("gitlab", "GitLab", GITLAB, "private-token", cfg.password),
        };
        let base = Url::parse(&cfg.url).map_err(|_| {
            anyhow::anyhow!(tr!(
                "invalid address of {label}",
                "adresse du {label} invalide"
            ))
        })?;
        if base.scheme() != "https" && !is_loopback_http(&base) {
            bail!(tr(
                "invalid address: https:// is required to send a token",
                "adresse invalide : https:// est obligatoire pour envoyer un jeton",
            ));
        }
        let mut token = HeaderValue::from_str(&value).map_err(|_| {
            anyhow::anyhow!(tr(
                "unreadable source configuration",
                "configuration de la source illisible"
            ))
        })?;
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

    /// One page, and the address of the next one as the server gives it. `size`: bytes read so far in this list.
    async fn page(
        &self,
        http: &reqwest::Client,
        address: &str,
        size: &mut usize,
    ) -> Result<(Vec<Entry>, Option<String>)> {
        let label = self.label;
        let url = self.base.join(address).map_err(|_| {
            anyhow::anyhow!(tr!(
                "unreadable {label} server response",
                "réponse du serveur {label} illisible"
            ))
        })?;
        // The token goes with each request: a next page elsewhere is never asked for.
        if url.origin() != self.base.origin() {
            bail!(tr!(
                "{label}: redirect to another site refused",
                "{label} : adresse vers un autre site refusée"
            ));
        }
        let resp = http
            .get(url)
            .headers(self.headers.clone())
            .send()
            .await
            .map_err(|e| {
                let detail = describe(&e);
                anyhow::anyhow!(tr!(
                    "{label} unreachable: {detail}",
                    "{label} injoignable : {detail}"
                ))
            })?;
        let status = resp.status();
        if status.is_redirection() {
            bail!(tr!(
                "{label}: redirect refused",
                "{label} : redirection refusée"
            ));
        }
        // GitHub says 403 when too many requests were made, which is not a refused token.
        let exhausted = resp
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|left| left == "0");
        if status == StatusCode::FORBIDDEN && exhausted {
            bail!(tr!(
                "{label} responded {}",
                "{label} a répondu {}",
                StatusCode::TOO_MANY_REQUESTS
            ));
        }
        if status != StatusCode::OK {
            bail!(tr!(
                "{label} responded {status}",
                "{label} a répondu {status}"
            ));
        }
        let next = next_page(resp.headers());
        let bytes = read_bounded(resp, MAX_BYTES, label).await?;
        *size += bytes.len();
        if *size > MAX_BYTES {
            bail!(tr!(
                "{label} too large (max {} MB)",
                "{label} trop volumineux (max {} Mo)",
                MAX_BYTES / 1_000_000
            ));
        }
        let entries = serde_json::from_slice(&bytes).map_err(|_| {
            anyhow::anyhow!(tr!(
                "unreadable {label} server response",
                "réponse du serveur {label} illisible"
            ))
        })?;
        Ok((entries, next))
    }

    /// Every list, page after page. The first request decides if the source works; a later one that fails
    /// ends its list only, or tasks of closed entries would stay open. `probe`: the first page of the open
    /// entries only.
    async fn read(&self, probe: bool) -> Result<Fetched> {
        let http = client(
            &self.base,
            self.allow_private,
            Duration::from_secs(30),
            reqwest::redirect::Policy::none(),
        )?;
        let mut items: Vec<IncomingItem> = Vec::new();
        let mut first = true;
        let (mut failure, mut cut) = (None, false);
        'lists: for &(prefix, path, pages) in self.lists {
            let open = pages > 1;
            if probe && !open {
                continue;
            }
            let (mut address, mut size) = (path.to_string(), 0);
            for page in 1..=pages {
                let (entries, next) = match self.page(&http, &address, &mut size).await {
                    Ok(read) => read,
                    Err(e) if first => return Err(e),
                    Err(e) => {
                        tracing::warn!(
                            "{}",
                            tr!(
                                "{}: incomplete reading: {e}",
                                "{} : lecture incomplète : {e}",
                                self.label
                            )
                        );
                        let why = helvyx_core::syncerr::explain(self.kind, &e.to_string());
                        let busy = why.code == "http_busy";
                        failure.get_or_insert(why);
                        if busy {
                            break 'lists;
                        }
                        break;
                    }
                };
                first = false;
                items.extend(entries.into_iter().map(|entry| self.item(prefix, entry)));
                let Some(next) = next else { break };
                if probe {
                    break;
                }
                cut |= open && page == pages;
                address = next;
            }
        }
        let notice = match failure {
            Some(why) => Some(tr!("Incomplete reading. {} {}", "Lecture incomplète. {} {}", why.message, why.action)),
            None => cut.then(|| {
                let max = MAX_PAGES * PER_PAGE;
                tr!("Incomplete reading: Helvyx reads at most {max} open entries of each {} list.", "Lecture incomplète : Helvyx lit au plus {max} entrées ouvertes de chaque liste {}.", self.label)
            }),
        };
        Ok(Fetched {
            items: Some(items),
            complete: notice.is_none(),
            notice,
            ..Default::default()
        })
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

/// The `rel="next"` address of the `Link` header: `<https://…?page=2>; rel="next", <…>; rel="last"`.
fn next_page(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(reqwest::header::LINK)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split('<').skip(1))
        .filter_map(|link| link.split_once('>'))
        .find(|(_, params)| {
            params
                .split([';', ','])
                .any(|p| p.trim().replace('"', "").eq_ignore_ascii_case("rel=next"))
        })
        .map(|(address, _)| address.to_string())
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
        self.read(false).await
    }

    async fn probe(&self) -> Result<Fetched> {
        self.read(true).await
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
        let (base, seen) = fake::server(vec![
            fake::http("200 OK", GITHUB_LIST),
            fake::http("200 OK", "[]"),
        ]);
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
        assert_eq!(seen.len(), 2);
        assert!(seen[0].starts_with("GET /issues?filter=assigned&state=open"));
        assert!(seen[1].starts_with("GET /issues?filter=assigned&state=closed"));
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
            fake::http("200 OK", "[]"),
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
        for (request, list) in seen[2..].iter().zip([
            "issues?scope=assigned_to_me&state=closed",
            "merge_requests?scope=assigned_to_me&state=merged",
            "merge_requests?scope=assigned_to_me&state=closed",
        ]) {
            assert!(request.starts_with(&format!("GET /sub/api/v4/{list}&")));
        }
        assert_eq!(seen.len(), 5);
        assert!(seen.iter().all(|r| r.contains("private-token: test-jeton")));
    }

    /// A page of `count` entries whose ids start at `from`, and its next page.
    fn page(from: usize, count: usize, state: &str, next: Option<&str>) -> String {
        let entries: Vec<_> = (from..from + count)
            .map(|id| serde_json::json!({"id": id, "title": "t", "state": state}))
            .collect();
        let link = next.map_or(String::new(), |next| {
            format!(
                "\r\nLink: </first>; rel=\"prev\", <{next}>; rel=\"next\", </last>; rel=\"last\""
            )
        });
        fake::http(
            &format!("200 OK{link}"),
            &serde_json::to_string(&entries).unwrap(),
        )
    }

    #[tokio::test]
    async fn every_page_of_the_open_entries_is_read() {
        let (base, seen) = fake::server(vec![
            page(1, 100, "open", Some("/issues?page=2")),
            page(101, 100, "open", Some("/issues?page=3")),
            page(201, 50, "open", None),
            // More closed entries than one page: the others are old, nothing is missing.
            page(1001, 100, "closed", Some("/issues?page=2")),
        ]);
        let fetched = forge("github", &base).fetch().await.unwrap();
        assert!(fetched.complete && fetched.notice.is_none());
        let items = fetched.items.unwrap();
        let open: std::collections::HashSet<_> = items
            .iter()
            .filter(|item| !item.done)
            .map(|item| &item.external_id)
            .collect();
        assert_eq!((open.len(), items.len()), (250, 350));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4);
        assert!(seen[2].starts_with("GET /issues?page=3 "));
        assert!(seen.iter().all(|r| r.contains("Bearer test-jeton"))); // verify-pr: ignore
    }

    #[tokio::test]
    async fn a_reading_that_stops_early_keeps_its_entries_and_says_so() {
        let (other, other_seen) = fake::server(vec![page(900, 1, "open", None)]);
        let elsewhere = format!("{other}/issues?page=2");
        let full = format!("[{}]", " ".repeat(16_000_000));
        for (replies, words, count, requests) in [
            (
                vec![
                    page(1, 100, "open", Some("/issues?page=2")),
                    fake::http("502 Bad Gateway", ""),
                    page(201, 1, "closed", None),
                ],
                "HTTP 502",
                101,
                3,
            ),
            // Asked to wait: no other request.
            (
                vec![
                    page(1, 100, "open", Some("/issues?page=2")),
                    fake::http("429 Too Many Requests", ""),
                ],
                "wait",
                100,
                2,
            ),
            (
                vec![
                    page(1, 100, "open", Some(&elsewhere)),
                    page(201, 1, "closed", None),
                ],
                "another site",
                101,
                2,
            ),
            // The size limit is for all the pages of a list. The closed entries are still read.
            (
                vec![
                    fake::http("200 OK\r\nLink: </issues?page=2>; rel=next", &full),
                    fake::http("200 OK", &full),
                    page(201, 1, "closed", None),
                ],
                "30 MB",
                1,
                3,
            ),
            // A server that always gives a next page: ten of them, then the closed entries.
            (
                vec![page(1, 1, "open", Some("/issues?page=2"))],
                "1000 open entries",
                11,
                11,
            ),
        ] {
            let (base, seen) = fake::server(replies);
            let fetched = forge("github", &base).fetch().await.unwrap();
            let notice = fetched.notice.unwrap();
            assert!(
                notice.starts_with("Incomplete reading") && notice.contains(words),
                "{notice}"
            );
            assert!(!fetched.complete && !notice.contains("test-jeton"));
            assert_eq!(fetched.items.unwrap().len(), count, "{words}");
            assert_eq!(seen.lock().unwrap().len(), requests, "{words}");
        }
        assert!(other_seen.lock().unwrap().is_empty());

        // The test of a source asks for one page of the open entries.
        let (base, seen) = fake::server(vec![page(1, 100, "open", Some("/issues?page=2"))]);
        let probe = forge("github", &base).probe().await.unwrap();
        assert_eq!(probe.items.unwrap().len(), 100);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_next_page_stays_on_the_server_of_the_source() {
        let forge = forge("gitlab", "https://git.example.ch/gitlab");
        // Refused before any request.
        for address in [
            "https://evil.example.ch/gitlab/api/v4/issues?page=2",
            "http://git.example.ch/gitlab/api/v4/issues?page=2",
            "https://git.example.ch:8443/gitlab/api/v4/issues?page=2",
            "//evil.example.ch/api/v4/issues?page=2",
        ] {
            let error = forge
                .page(&reqwest::Client::new(), address, &mut 0)
                .await
                .err()
                .unwrap();
            assert!(error.to_string().contains("another site"), "{address}");
        }
        let mut headers = HeaderMap::new();
        assert_eq!(next_page(&headers), None);
        let link = r#"<https://git.example.ch/gitlab/api/v4/issues?labels=a,b&page=1>; rel="first", <https://git.example.ch/gitlab/api/v4/issues?labels=a,b&page=3>; rel="next""#;
        headers.insert("link", HeaderValue::from_static(link));
        assert_eq!(
            next_page(&headers).as_deref(),
            Some("https://git.example.ch/gitlab/api/v4/issues?labels=a,b&page=3")
        );
        headers.insert("link", HeaderValue::from_static(r#"</a>; rel="last""#));
        assert_eq!(next_page(&headers), None);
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
                (fake::http("401 Unauthorized", ""), "http_auth", "token"),
                (fake::http("403 Forbidden", ""), "http_auth", "token"),
                (limited.clone(), "http_busy", "wait"),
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
