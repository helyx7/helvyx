//! Plain text of a PDF file, for the search (ADR-025).
//!
//! The file is untrusted and poppler is C++: `pdftotext` runs as its own process, never in the server. It gets
//! the file on its standard input, an almost empty environment and an empty folder. A shell sets the limits
//! before it becomes `pdftotext`; Helvyx limits the time and the size of the answer once more.

use std::ffi::OsString;
use std::io::{Error, Result};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, sink};
use tokio::process::Command;

/// Raise it when the reader gets better: every PDF is then read again, a few at each sync.
pub const VERSION: u32 = 1;

const PROGRAM: &str = "pdftotext";
const MAX_PAGES: u32 = 300;
/// Same cap as the text files of [`super::local`].
const MAX_CHARS: usize = 200_000;
/// 200,000 characters of 4 bytes, and as much again for the spaces of the layout.
const MAX_OUTPUT: u64 = 1_600_000;
const NO_LIMITS: i32 = 125;

/// `$1` memory in KiB, `$2` processor time in seconds, then the command. No file can be written.
const LIMITED: &str = r#"ulimit -v "$1" && ulimit -t "$2" && ulimit -f 0 && ulimit -c 0 || exit 125
shift 2; exec "$@""#;

struct Limits {
    memory_kib: u32,
    cpu_seconds: u32,
    time: Duration,
}

const LIMITS: Limits = Limits {
    memory_kib: 512 * 1024,
    // The tests of the sync wait for a file without end.
    cpu_seconds: if cfg!(test) { 1 } else { 10 },
    time: Duration::from_secs(15),
};

#[derive(Debug, PartialEq)]
pub enum Reading {
    Text(String),
    /// Nothing to find in this file, and why. Reading it again would not help.
    NoText(String),
    /// Too slow, or killed by the system, and why. A busy computer does this to a good file too.
    Stopped(String),
    /// This computer cannot read any PDF now, and why.
    Unavailable(String),
}

/// Whether `pdftotext` is on this computer.
pub fn installed() -> bool {
    std::env::split_paths(&search_path()).any(|dir| {
        std::fs::metadata(dir.join(PROGRAM))
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

fn search_path() -> OsString {
    std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into())
}

pub async fn read(file: std::fs::File) -> Reading {
    let pages = MAX_PAGES.to_string();
    let command = [PROGRAM, "-enc", "UTF-8", "-l", &pages, "-", "-"];
    run(&command, file, LIMITS)
        .await
        .unwrap_or_else(|e| Reading::Unavailable(e.to_string()))
}

async fn run(command: &[&str], file: std::fs::File, limits: Limits) -> Result<Reading> {
    let folder = PrivateFolder::new()?;
    let mut child = Command::new("sh")
        .args(["-c", LIMITED, "sh"])
        .arg(limits.memory_kib.to_string())
        .arg(limits.cpu_seconds.to_string())
        .args(command)
        // Database address, tokens and settings stay here.
        .env_clear()
        .env("PATH", search_path())
        .env("LC_ALL", "C.UTF-8")
        .current_dir(&folder.0)
        .stdin(file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let group = child.id();
    let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Error::other("no output"));
    };
    let (mut text, mut errors) = (Vec::new(), Vec::new());
    let answer = async {
        let text = async {
            stdout.take(MAX_OUTPUT).read_to_end(&mut text).await?;
            let full = text.len() as u64 == MAX_OUTPUT;
            if full {
                kill_group(group).await;
            }
            Ok::<_, Error>(full)
        };
        let errors = async {
            (&mut stderr).take(4096).read_to_end(&mut errors).await?;
            tokio::io::copy(&mut stderr, &mut sink()).await
        };
        let (full, _) = tokio::try_join!(text, errors)?;
        Ok::<_, Error>((full, child.wait().await?))
    };
    let answer = tokio::time::timeout(limits.time, answer).await;
    if !matches!(answer, Ok(Ok(_))) {
        kill_group(group).await;
        child.kill().await?;
    }
    let Ok(answer) = answer else {
        return Ok(Reading::Stopped("too slow".into()));
    };
    let (full, status) = answer?;
    Ok(match status.code() {
        Some(0) => clean(&text),
        _ if full => clean(&text),
        Some(NO_LIMITS) => Reading::Unavailable("the limits cannot be set".into()),
        Some(126 | 127) => Reading::Unavailable(format!("{PROGRAM} does not start")),
        _ => {
            let errors = String::from_utf8_lossy(&errors);
            let first = errors.lines().next().unwrap_or_default();
            let reason = format!("{status}, {first:?}");
            // SIGKILL: the processor limit, or a computer without memory.
            match status.signal() {
                Some(9) => Reading::Stopped(reason),
                _ => Reading::NoText(reason),
            }
        }
    })
}

/// The process and all it started. The caller has not waited for it yet, so the number is still its own.
async fn kill_group(group: Option<u32>) {
    if let Some(group) = group {
        let _ = Command::new("sh")
            .args(["-c", r#"kill -s KILL -- "-$1""#, "sh"])
            .arg(group.to_string())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

/// Single spaces, no empty line, no NUL (PostgreSQL refuses it), and letters instead of ligatures: "ﬁn" is
/// found by "fin".
fn clean(raw: &[u8]) -> Reading {
    let mut text = String::new();
    for line in String::from_utf8_lossy(raw).lines() {
        let mut words = line.split_whitespace().peekable();
        if words.peek().is_some() && !text.is_empty() {
            text.push('\n');
        }
        while let Some(word) = words.next() {
            for c in word.chars() {
                match c {
                    '\0' | '\u{ad}' => {}
                    'ﬀ' => text.push_str("ff"),
                    'ﬁ' => text.push_str("fi"),
                    'ﬂ' => text.push_str("fl"),
                    'ﬃ' => text.push_str("ffi"),
                    'ﬄ' => text.push_str("ffl"),
                    'ﬅ' | 'ﬆ' => text.push_str("st"),
                    c => text.push(c),
                }
            }
            if words.peek().is_some() {
                text.push(' ');
            }
        }
    }
    if let Some((end, _)) = text.char_indices().nth(MAX_CHARS) {
        text.truncate(end);
    }
    if text.is_empty() {
        return Reading::NoText("no text in it, maybe a scan".into());
    }
    Reading::Text(text)
}

/// An empty folder that only this user can open, removed at the end.
struct PrivateFolder(PathBuf);

impl PrivateFolder {
    fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!(
            "helvyx-pdf-{}-{}-{}",
            std::process::id(),
            now.as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        // Fails when the name exists, link included.
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for PrivateFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
pub(crate) use tests::{endless, pdf};

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF with these objects after the catalog (1), the page list (2) and the page (3). Object 4 is what the
    /// page shows, 5 its font.
    fn pdf_with(objects: &[String], trailer: &str) -> Vec<u8> {
        let mut all = vec![
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Contents 4 0 R
              /Resources<</Font<</F 5 0 R>>/XObject<</X 6 0 R>>>>>>"
                .into(),
        ];
        all.extend_from_slice(objects);
        let mut out = "%PDF-1.7\n".to_string();
        let mut index = format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1);
        for (i, object) in all.iter().enumerate() {
            index += &format!("{:010} 00000 n \n", out.len());
            out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let start = out.len();
        let size = all.len() + 1;
        out += &format!(
            "{index}trailer<</Size {size}/Root 1 0 R{trailer}>>\nstartxref\n{start}\n%%EOF"
        );
        out.into_bytes()
    }

    fn stream(entries: &str, body: &str) -> String {
        format!(
            "<<{entries}/Length {}>>stream\n{body}\nendstream",
            body.len()
        )
    }

    /// `\351` is é and `\001` the ligature "fi".
    const FONT: &str = "<</Type/Font/Subtype/Type1/BaseFont/Helvetica
        /Encoding<</BaseEncoding/WinAnsiEncoding/Differences[1/fi]>>>>";

    /// One page with these texts at these places.
    pub(crate) fn pdf(texts: &[(u32, u32, &str)]) -> Vec<u8> {
        pdf_ending(texts, "")
    }

    fn pdf_ending(texts: &[(u32, u32, &str)], trailer: &str) -> Vec<u8> {
        let page: String = texts
            .iter()
            .map(|(x, y, text)| format!("BT /F 12 Tf {x} {y} Td ({text}) Tj ET\n"))
            .collect();
        pdf_with(&[stream("", &page), FONT.into()], trailer)
    }

    /// A page of forms, each one drawing the next ten times: ten thousand million times the last one.
    pub(crate) fn endless() -> Vec<u8> {
        let mut objects = vec![stream("", "/X Do"), FONT.to_string()];
        for next in 7..=16 {
            let entries = format!(
                "/Type/XObject/Subtype/Form/BBox[0 0 600 800]/Resources<</XObject<</X {next} 0 R>>>>"
            );
            objects.push(stream(&entries, &"/X Do ".repeat(10)));
        }
        let entries = "/Type/XObject/Subtype/Form/BBox[0 0 600 800]";
        objects.push(stream(entries, ""));
        pdf_with(&objects, "")
    }

    fn file(bytes: &[u8]) -> std::fs::File {
        use std::io::{Seek, Write};
        let folder = PrivateFolder::new().unwrap();
        let path = folder.0.join("f");
        let mut file = std::fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        file.write_all(bytes).unwrap();
        file.rewind().unwrap();
        file
    }

    async fn text_of(bytes: &[u8]) -> String {
        assert!(
            installed(),
            "install poppler-utils (Debian) or poppler (Arch)"
        );
        match read(file(bytes)).await {
            Reading::Text(text) => text,
            other => panic!("{other:?}"),
        }
    }

    async fn reason(bytes: &[u8]) -> String {
        match read(file(bytes)).await {
            Reading::NoText(reason) => reason,
            other => panic!("{other:?}"),
        }
    }

    fn limits(cpu_seconds: u32, millis: u64) -> Limits {
        Limits {
            memory_kib: LIMITS.memory_kib,
            cpu_seconds,
            time: Duration::from_millis(millis),
        }
    }

    async fn script(script: &str, limits: Limits) -> Reading {
        run(&["sh", "-c", script], file(b"input"), limits)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn accents_and_ligatures_are_plain_letters() {
        let bytes = pdf(&[(50, 700, r"L'\351l\350ve d\351\001nit la photosynth\350se")]);
        assert_eq!(text_of(&bytes).await, "L'élève définit la photosynthèse");
    }

    #[tokio::test]
    async fn two_columns_are_read_one_after_the_other_and_cut_words_are_joined() {
        let left = [
            "Les plantes font la photo-",
            "synth\\350se avec la lumi\\350re",
        ];
        let right = ["Le noyau contient les chro-", "mosomes de la cellule"];
        let mut texts = Vec::new();
        // Written line by line across the page, as many programs do.
        for i in 0..2 {
            let y = 700 - 15 * i as u32;
            texts.extend([(50, y, left[i]), (330, y, right[i])]);
        }
        let text = text_of(&pdf(&texts)).await;
        assert!(text.contains("la photosynthèse"), "{text}");
        assert!(text.contains("les chromosomes"), "{text}");
        assert!(text.find("lumière") < text.find("noyau"), "{text}");
    }

    #[tokio::test]
    async fn an_encrypted_a_damaged_and_a_scanned_file_give_a_reason() {
        let texts = [(50, 700, "secret")];
        let key = "00".repeat(32);
        let encrypted = pdf_ending(
            &texts,
            &format!(
                "/ID[<00><00>]/Encrypt<</Filter/Standard/V 1/R 2/Length 40/P -4/O<{key}>/U<{key}>>>"
            ),
        );
        let why = reason(&encrypted).await;
        assert!(why.contains("Incorrect password"), "{why}");
        for damaged in [&b""[..], b"%PDF-1.7\n\0", &pdf(&texts)[..200]] {
            assert!(!reason(damaged).await.is_empty());
        }
        assert_eq!(reason(&pdf(&[])).await, "no text in it, maybe a scan");
    }

    #[tokio::test]
    async fn a_file_without_end_is_stopped() {
        let command = [PROGRAM, "-", "-"];
        let start = std::time::Instant::now();
        let time = run(&command, file(&endless()), limits(10, 500)).await;
        assert_eq!(time.unwrap(), Reading::Stopped("too slow".into()));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn the_memory_is_limited() {
        // `tail` keeps 300 MB in memory, then writes them: only the memory limit can stop it.
        let hungry = "head -c 300000000 /dev/zero | tail -c 300000000 | wc -c";
        for (memory_kib, written) in [(128 * 1024, "0"), (1024 * 1024, "300000000")] {
            let limits = Limits {
                memory_kib,
                ..limits(20, 30_000)
            };
            let seen = script(hungry, limits).await;
            assert_eq!(seen, Reading::Text(written.into()), "{memory_kib} KiB");
        }
    }

    #[tokio::test]
    async fn the_child_sees_no_setting_of_helvyx_and_an_empty_private_folder() {
        // PATH of the test, always set: cargo sets many more variables that must not pass.
        assert!(std::env::vars().any(|(name, _)| name.starts_with("CARGO")));
        let show = "env | cut -d= -f1 | sort; ls -A; stat -c %a .; pwd";
        let Reading::Text(seen) = script(show, limits(5, 5_000)).await else {
            panic!()
        };
        let mut lines: Vec<&str> = seen.lines().collect();
        let folder = lines.pop().unwrap();
        // The shell itself adds some of them.
        lines.retain(|l| !["PWD", "OLDPWD", "SHLVL", "_"].contains(l));
        assert_eq!(lines, ["LC_ALL", "PATH", "700"]);
        assert!(folder.contains("helvyx-pdf-") && !std::path::Path::new(folder).exists());
    }

    #[tokio::test]
    async fn the_answer_the_time_and_the_whole_group_are_limited() {
        let Reading::Text(text) = script("yes été", limits(10, 10_000)).await else {
            panic!()
        };
        assert_eq!(text.chars().count(), MAX_CHARS);
        assert!(matches!(
            script("while :; do :; done", limits(1, 10_000)).await,
            Reading::Stopped(why) if why != "too slow"
        ));
        // Errors without end do not fill the memory, nor block the reading.
        let noisy = script("yes no >&2", limits(10, 300)).await;
        assert_eq!(noisy, Reading::Stopped("too slow".into()));
        assert!(matches!(
            script("echo a > file", limits(5, 5_000)).await,
            Reading::NoText(_)
        ));

        let folder = PrivateFolder::new().unwrap();
        let pids = folder.0.join("pids");
        let fifo = pids.display();
        std::fs::write(&pids, "").unwrap();
        // The size limit of a written file does not apply to an empty one: the numbers go through names.
        let start = format!("mkdir {fifo}-$$; sleep 60 & mkdir {fifo}-$!; wait");
        let stopped = script(&start, limits(5, 700)).await;
        assert_eq!(stopped, Reading::Stopped("too slow".into()));
        let started: Vec<String> = std::fs::read_dir(&folder.0)
            .unwrap()
            .filter_map(|e| {
                let name = e.unwrap().file_name().into_string().unwrap();
                name.strip_prefix("pids-").map(String::from)
            })
            .collect();
        assert_eq!(started.len(), 2);
        // An orphan is taken over and cleaned by the system, a moment later.
        tokio::time::sleep(Duration::from_millis(300)).await;
        for pid in started {
            let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            assert!(state.is_empty(), "{state}");
        }
    }

    #[tokio::test]
    async fn a_missing_program_is_not_the_fault_of_the_file() {
        let missing = run(&["helvyx-no-such-program"], file(b""), LIMITS).await;
        assert!(matches!(missing.unwrap(), Reading::Unavailable(_)));
    }
}
