//! Fonts and pictures of the styles (DESIGN.md, section 2), embedded in the binary. They are public: the login page needs them.
//! The names carry no version: replace a file under a new name. A new file also goes in `SHELL` of `assets/sw.js` (a test compares them).

use axum::{
    extract::Path,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

macro_rules! files {
    ($($folder:literal: $($name:literal),+;)+) => {
        /// (address, contents)
        pub const FILES: &[(&str, &[u8])] = &[$($((
            concat!("/", $folder, "/", $name),
            include_bytes!(concat!("../assets/", $folder, "/", $name)),
        )),+),+];
    };
}

files! {
    "fonts": "gugi.woff2", "figtree.woff2", "syne.woff2", "archivo.woff2", "martianmono.woff2";
    "art": "retro-hero-noir.svg", "retro-hero-blanc.svg", "retro-small-noir.svg", "retro-small-blanc.svg",
        "chrome-h.webp", "chrome-star.webp", "chrome-0.webp", "chrome-1.webp", "chrome-2.webp", "chrome-3.webp",
        "chrome-4.webp", "chrome-5.webp", "chrome-6.webp", "chrome-7.webp", "chrome-8.webp", "chrome-9.webp";
}

pub async fn font(Path(name): Path<String>) -> Response {
    serve(&format!("/fonts/{name}"))
}

pub async fn art(Path(name): Path<String>) -> Response {
    serve(&format!("/art/{name}"))
}

fn serve(path: &str) -> Response {
    let Some((_, bytes)) = FILES.iter().find(|(known, _)| *known == path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = match path.rsplit('.').next() {
        Some("woff2") => "font/woff2",
        Some("svg") => "image/svg+xml",
        _ => "image/webp",
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        *bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::FILES;

    #[test]
    fn every_style_file_is_in_the_offline_list() {
        let worker = include_str!("../assets/sw.js");
        for (path, _) in FILES {
            assert!(worker.contains(&format!("'{path}'")), "sw.js: {path}");
        }
    }
}
