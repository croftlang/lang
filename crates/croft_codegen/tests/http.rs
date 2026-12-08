//! Std.Http through CurlHttp, against a small server the test runs itself.
//! Skipped where there is no C compiler or no libcurl to build against.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use support::{compile, generate, has_c_compiler};

/// Answers `count` requests: `/hello` with "hello", anything else with the
/// body it was sent.
fn serve(listener: TcpListener, count: usize) {
    for stream in listener.incoming().take(count) {
        let mut stream = stream.expect("a connection");
        let mut request = Vec::new();
        let mut buffer = [0; 1024];

        let body = loop {
            let read = stream.read(&mut buffer).expect("a request");
            request.extend_from_slice(&buffer[..read]);

            let text = String::from_utf8_lossy(&request).to_string();

            let Some(end) = text.find("\r\n\r\n") else {
                continue;
            };

            let length = text
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(str::to_string)
                })
                .and_then(|length| length.trim().parse::<usize>().ok())
                .unwrap_or(0);

            if request.len() >= end + 4 + length {
                break text[end + 4..end + 4 + length].to_string();
            }
        };

        let answer = if String::from_utf8_lossy(&request).starts_with("GET /hello") {
            "hello".to_string()
        } else {
            body
        };

        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );

        stream.write_all(reply.as_bytes()).expect("an answer");
    }
}

/// Answers every request it gets, for as long as the test runs: `/moved`
/// redirects to `/hello`, `/hello` answers "hello", and `/loop` redirects to
/// itself until it has been asked 20 times, then answers "looped". Each
/// answer has an `X-Step` header and a cookie naming the step.
fn serve_redirects(listener: TcpListener) {
    let mut loops = 0;

    for stream in listener.incoming() {
        let mut stream = stream.expect("a connection");
        let mut request = Vec::new();
        let mut buffer = [0; 1024];

        while !String::from_utf8_lossy(&request).contains("\r\n\r\n") {
            let read = stream.read(&mut buffer).expect("a request");

            if read == 0 {
                break;
            }

            request.extend_from_slice(&buffer[..read]);
        }

        let text = String::from_utf8_lossy(&request).to_string();

        let reply = if text.starts_with("GET /moved") {
            redirect("/hello", "moved")
        } else if text.starts_with("GET /loop") && loops < 20 {
            loops += 1;
            redirect("/loop", "loop")
        } else if text.starts_with("GET /loop") {
            answer("looped", "loop")
        } else {
            answer("hello", "final")
        };

        stream.write_all(reply.as_bytes()).ok();
    }
}

/// A redirect to `location`, with its own `X-Step` header and cookie.
fn redirect(location: &str, step: &str) -> String {
    format!(
        "HTTP/1.1 301 Moved Permanently\r\nLocation: {location}\r\nX-Step: {step}\r\nSet-Cookie: step={step}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

/// A 200 answer with that body and `X-Step` header and cookie.
fn answer(body: &str, step: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Step: {step}\r\nSet-Cookie: step={step}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Answers every request it gets, for as long as the test runs, with its
/// method, its path, or the path's length when that is long, and its `X-`
/// headers in the order they came, and keeps each request's head in `seen`.
fn serve_headers(listener: TcpListener, seen: Arc<Mutex<Vec<String>>>) {
    for stream in listener.incoming() {
        let mut stream = stream.expect("a connection");
        let mut request = Vec::new();
        let mut buffer = [0; 1024];

        while !String::from_utf8_lossy(&request).contains("\r\n\r\n") {
            let read = stream.read(&mut buffer).expect("a request");

            if read == 0 {
                break;
            }

            request.extend_from_slice(&buffer[..read]);
        }

        let text = String::from_utf8_lossy(&request).to_string();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
        let mut words = head.split(' ');
        let method = words.next().unwrap_or("");
        let path = words.next().unwrap_or("");

        let path = if path.len() > 20 {
            path.len().to_string()
        } else {
            path.to_string()
        };

        let headers: Vec<String> = (head.lines().skip(1))
            .filter(|line| line.to_lowercase().starts_with("x-"))
            .map(|line| line.replace(' ', ""))
            .collect();

        let body = format!("{method} {path} {}", headers.join(","));
        seen.lock().unwrap().push(head);

        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );

        stream.write_all(reply.as_bytes()).ok();
    }
}

/// Answers every request it gets, for as long as the test runs, as one of two
/// origins: `/to/CODE/same` redirects with that status to `/landed` here,
/// `/to/CODE/other` to `/landed` on `other`, `/to/CODE/back` to
/// `/to/CODE/home` on `other`, and `/to/CODE/home` to `/landed` on `other`.
/// `/landed` answers with the request's method, its `X-` headers and its body.
fn serve_hops(listener: TcpListener, other: String) {
    for stream in listener.incoming() {
        let mut stream = stream.expect("a connection");
        let mut request = Vec::new();
        let mut buffer = [0; 1024];

        let (head, body) = loop {
            let read = stream.read(&mut buffer).expect("a request");
            request.extend_from_slice(&buffer[..read]);

            let text = String::from_utf8_lossy(&request).to_string();

            let Some(end) = text.find("\r\n\r\n") else {
                if read == 0 {
                    break (text, String::new());
                }

                continue;
            };

            let length = text
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(str::to_string)
                })
                .and_then(|length| length.trim().parse::<usize>().ok())
                .unwrap_or(0);

            if request.len() >= end + 4 + length {
                break (
                    text[..end].to_string(),
                    text[end + 4..end + 4 + length].to_string(),
                );
            }
        };

        let mut words = head.split(' ');
        let method = words.next().unwrap_or("");
        let path: Vec<&str> = words.next().unwrap_or("").split('/').collect();

        let reply = match path.as_slice() {
            ["", "to", code, "same"] => moved(code, "/landed"),
            ["", "to", code, "other"] => moved(code, &format!("http://{other}/landed")),
            ["", "to", code, "back"] => moved(code, &format!("http://{other}/to/{code}/home")),
            ["", "to", code, "home"] => moved(code, &format!("http://{other}/landed")),
            _ => {
                let headers: Vec<String> = (head.lines().skip(1))
                    .filter(|line| line.to_lowercase().starts_with("x-"))
                    .map(|line| line.replace(' ', ""))
                    .collect();

                let landed = format!("{method} [{}] ({body})", headers.join(","));

                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{landed}",
                    landed.len()
                )
            }
        };

        stream.write_all(reply.as_bytes()).ok();
    }
}

/// A redirect with that status to `location`.
fn moved(code: &str, location: &str) -> String {
    format!(
        "HTTP/1.1 {code} Moved\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

/// Builds the program of that name in `tests/programs`, with SERVER replaced
/// by `address` in each of its files, and gives back the folder holding it.
/// Gives back nothing where there is no C compiler or no libcurl headers.
fn build(name: &str, files: &[&str], address: &str) -> Option<(PathBuf, PathBuf)> {
    build_with(name, files, &[("SERVER", address)])
}

/// Builds the program of that name in `tests/programs`, with each word in
/// `replacements` replaced by its text in each of its files, and gives back
/// the folder holding it. Gives back nothing where there is no C compiler or
/// no libcurl headers.
fn build_with(
    name: &str,
    files: &[&str],
    replacements: &[(&str, &str)],
) -> Option<(PathBuf, PathBuf)> {
    if !has_c_compiler() {
        return None;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name);

    let folder = std::env::temp_dir().join(format!("croft_{name}_source_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    for file in files {
        let mut text = fs::read_to_string(source.join(file)).unwrap();

        for (word, replacement) in replacements {
            text = text.replace(word, replacement);
        }

        fs::write(folder.join(file), text).unwrap();
    }

    let output = generate(&folder, "test", name);

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_http.c",
            "program.c",
            "-lcurl",
            "-o",
            "program",
        ],
    );

    if String::from_utf8_lossy(&built.stderr).contains("curl/curl.h") {
        eprintln!("skipping: libcurl's headers are not installed");
        return None;
    }

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    Some((output, folder))
}

#[test]
fn gets_and_posts_through_curl() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address").to_string();

    let Some((output, folder)) = build("http", &["croft.toml", "fetch.croft"], &address) else {
        return;
    };

    let server = thread::spawn(move || serve(listener, 2));

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    server.join().expect("the server ends");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "200\nhello\n5\nsent\n"
    );

    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(folder).ok();
}

#[test]
fn follows_few_redirects_keeps_the_last_headers_and_only_speaks_http() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address").to_string();

    let Some((output, folder)) = build(
        "http_redirects",
        &["croft.toml", "redirects.croft"],
        &address,
    ) else {
        return;
    };

    // The server answers for as long as the test runs; it ends with it.
    thread::spawn(move || serve_redirects(listener));

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "200\nhello\nfinal\nnone\n4\nstep=final\nunreachable\nunreachable\n"
    );

    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(folder).ok();
}

#[test]
fn sends_headers_and_long_urls_and_refuses_headers_that_break_lines() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address").to_string();

    let Some((output, folder)) = build(
        "http_request_headers",
        &["croft.toml", "send.croft"],
        &address,
    ) else {
        return;
    };

    // The server answers for as long as the test runs; it ends with it.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    thread::spawn(move || serve_headers(listener, kept));

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "GET /seen X-Token:abc,X-Empty:\nGET 991 \nPUT /seen X-Kind:save\n\
         unreachable\nunreachable\nunreachable\nunreachable\n"
    );

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.iter().all(|head| !head.contains("X-Evil")), "{seen:?}");

    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(folder).ok();
}

/// 303 turns any method into GET and 301 or 302 turn POST into GET, each
/// leaving the body behind; 307 and 308 keep both. Headers the program set
/// go only to the origin it named, even when a later redirect comes back.
#[test]
fn follows_redirects_with_the_standard_methods_and_keeps_headers_to_one_origin() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address").to_string();
    let other_listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let other = other_listener.local_addr().expect("an address").to_string();

    let Some((output, folder)) = build_with(
        "http_redirect_methods",
        &["croft.toml", "hops.croft"],
        &[("SERVER", &address), ("OTHER", &other)],
    ) else {
        return;
    };

    // Both servers answer for as long as the test runs; they end with it.
    let back = address.clone();
    let there = other.clone();
    thread::spawn(move || serve_hops(listener, there));
    thread::spawn(move || serve_hops(other_listener, back));

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "GET [X-Key:k] ()\n\
         GET [X-Key:k] ()\n\
         DELETE [X-Key:k] ()\n\
         PUT [X-Key:k] (data)\n\
         GET [X-Key:k] ()\n\
         GET [X-Key:k] ()\n\
         POST [X-Key:k] (data)\n\
         PUT [X-Key:k] (data)\n\
         GET [] ()\n\
         POST [] (data)\n\
         DELETE [] ()\n\
         POST [] (data)\n"
    );

    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(folder).ok();
}
