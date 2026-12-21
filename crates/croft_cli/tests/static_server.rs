//! The static file server in `tests/fixtures/static-server`, a Croft
//! program built on `std.http`'s `Server` and `std.files`'s `Files`,
//! serving its `public` folder over real sockets.

#![cfg(unix)]

mod serving;

use std::fs;
use std::path::Path;
use std::process::Command;

use serving::{exchange, Running};

/// Starts the static server for the test `name`, serving `public`.
fn start(name: &str) -> Option<Running> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/static-server");

    serving::start(&source, &format!("static_{name}"), &["public"])
}

/// What the server answers to `GET path`, on a connection of its own.
fn get(server: &Running, path: &str) -> String {
    exchange(
        server,
        &format!("GET {path} HTTP/1.1\r\nHost: here\r\nConnection: close\r\n\r\n"),
    )
}

#[test]
fn serves_files_with_their_mime_types() {
    let Some(server) = start("files") else {
        return;
    };

    let home = get(&server, "/");

    assert!(home.starts_with("HTTP/1.1 200 OK\r\n"), "{home}");
    assert!(
        home.contains("content-type: text/html; charset=utf-8\r\n"),
        "{home}"
    );
    assert!(home.ends_with("<p>Home</p>\n"), "{home}");

    let styles = get(&server, "/styles.css");

    assert!(
        styles.contains("content-type: text/css; charset=utf-8\r\n"),
        "{styles}"
    );
    assert!(styles.ends_with("body { color: green; }\n"), "{styles}");
}

/// A folder's `index.html` answers for the folder, with or without its
/// last `/`.
#[test]
fn serves_a_folder_from_its_index() {
    let Some(server) = start("folders") else {
        return;
    };

    for path in ["/docs/", "/docs"] {
        let docs = get(&server, path);

        assert!(docs.starts_with("HTTP/1.1 200 OK\r\n"), "{path}: {docs}");
        assert!(docs.ends_with("<p>Docs</p>\n"), "{path}: {docs}");
    }
}

/// A path that would leave the folder gets 400, however it's spelled, and
/// one that names nothing gets 404.
#[test]
fn refuses_paths_outside_the_folder() {
    let Some(server) = start("paths") else {
        return;
    };

    for path in [
        "/../croft.toml",
        "/docs/../../croft.toml",
        "/%2e%2e/croft.toml",
        "/a\\b",
    ] {
        let answer = get(&server, path);

        assert!(answer.starts_with("HTTP/1.1 400 "), "{path}: {answer}");
    }

    assert!(get(&server, "/missing.html").starts_with("HTTP/1.1 404 "));
}

/// Only GET and HEAD are served.
#[test]
fn serves_only_get_and_head() {
    let Some(server) = start("methods") else {
        return;
    };

    let posted = exchange(
        &server,
        "POST / HTTP/1.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );

    assert!(posted.starts_with("HTTP/1.1 405 "), "{posted}");
    assert!(posted.contains("allow: GET, HEAD\r\n"), "{posted}");

    let head = exchange(&server, "HEAD / HTTP/1.1\r\nConnection: close\r\n\r\n");

    assert!(head.contains("content-length: 49\r\n"), "{head}");
    assert!(head.ends_with("\r\n\r\n"), "{head}");
}

/// A file larger than one part goes out in parts, whole.
#[test]
fn sends_a_large_file_in_parts() {
    let Some(server) = start("large") else {
        return;
    };

    let content: String = (0..30000)
        .map(|at| char::from(b'a' + (at % 26) as u8))
        .collect();
    fs::write(server.folder.join("public/large.txt"), &content).unwrap();

    let answer = get(&server, "/large.txt");

    assert!(
        answer.starts_with("HTTP/1.1 200 OK\r\n"),
        "{}",
        &answer[..80]
    );
    assert!(answer.contains("content-length: 30000\r\n"));
    assert!(answer.ends_with(&format!("\r\n\r\n{content}")));
}

/// Something in the folder that isn't a file, such as a FIFO, gets 404
/// without the server waiting on it, and the server goes on serving.
#[test]
fn never_waits_on_a_fifo() {
    let Some(server) = start("fifo") else {
        return;
    };

    let fifo = server.folder.join("public/pipe");

    assert!(Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap()
        .success());

    assert!(get(&server, "/pipe").starts_with("HTTP/1.1 404 "));
    assert!(get(&server, "/").starts_with("HTTP/1.1 200 OK\r\n"));
}
