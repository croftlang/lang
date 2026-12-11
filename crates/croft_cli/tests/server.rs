//! `Std.Http`'s `Server` through `SocketServer`, driven over real sockets.
//! POSIX only, like the adapter.
//! The program in `tests/server` answers each request with what it read,
//! and its target's timeouts are a second or two, so slow clients are
//! quick to test.

#![cfg(unix)]

mod serving;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serving::{connect, exchange, read_all, read_answer, Running};

/// Starts the echo server for the test `name`.
fn start(name: &str) -> Option<Running> {
    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");

    serving::start(&source, &format!("server_{name}"), &[])
}

#[test]
fn answers_a_request_with_its_headers_and_cookies() {
    let Some(server) = start("answers") else {
        return;
    };

    let answer = exchange(
        &server,
        "GET /echo?x=1 HTTP/1.1\r\nHost: here\r\nX-Name: Bri\r\nConnection: close\r\n\r\n",
    );

    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.contains("content-type: text/plain\r\n"), "{answer}");
    assert!(
        answer.contains("set-cookie: seen=yes\r\nset-cookie: again=no\r\n"),
        "{answer}"
    );
    assert!(answer.contains("connection: close\r\n"), "{answer}");
    assert!(
        answer.ends_with("\r\n\r\nGET\n/echo\nx=1\nBri\n"),
        "{answer}"
    );
}

/// A connection stays open for the next request, and requests sent before
/// their answers come are answered in order.
#[test]
fn keeps_a_connection_open_for_the_next_request() {
    let Some(server) = start("keeps") else {
        return;
    };

    let mut stream = connect(&server);

    stream.write_all(b"GET /one HTTP/1.1\r\n\r\n").unwrap();
    assert!(read_answer(&mut stream).ends_with("GET\n/one\n\n-\n"));

    stream
        .write_all(b"GET /two HTTP/1.1\r\n\r\nGET /three HTTP/1.1\r\nConnection: close\r\n\r\n")
        .unwrap();

    let rest = read_all(&mut stream);
    let two = rest.find("/two").expect("the second answer");
    let three = rest.find("/three").expect("the third answer");

    assert!(two < three, "{rest}");
}

#[test]
fn reads_a_body_and_leaves_it_out_of_an_answer_to_head() {
    let Some(server) = start("bodies") else {
        return;
    };

    let posted = exchange(
        &server,
        "POST /notes HTTP/1.1\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
    );

    assert!(posted.ends_with("POST\n/notes\n\n-\nhello"), "{posted}");

    let head = exchange(&server, "HEAD / HTTP/1.1\r\nConnection: close\r\n\r\n");

    assert!(head.contains("content-length: 10\r\n"), "{head}");
    assert!(head.ends_with("\r\n\r\n"), "{head}");
}

/// Requests the server won't hand to Croft code get an answer from the
/// server itself, and the connection closes.
#[test]
fn refuses_requests_it_cant_hand_out() {
    let Some(server) = start("refuses") else {
        return;
    };

    let refusals = [
        ("NONSENSE\r\n\r\n", "400 Bad Request"),
        ("GET nowhere HTTP/1.1\r\n\r\n", "400 Bad Request"),
        ("BREW / HTTP/1.1\r\n\r\n", "501 Not Implemented"),
        ("GET / HTTP/2.0\r\n\r\n", "505 HTTP Version Not Supported"),
        (
            "POST / HTTP/1.1\r\nContent-Length: 1000\r\n\r\n",
            "413 Content Too Large",
        ),
        (
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "501 Not Implemented",
        ),
    ];

    for (request, status) in refusals {
        let answer = exchange(&server, request);

        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}\r\n")),
            "{request:?} got {answer:?}"
        );
    }

    let long = format!("GET / HTTP/1.1\r\nX-Long: {}\r\n\r\n", "a".repeat(9000));

    assert!(exchange(&server, &long).starts_with("HTTP/1.1 431 "));
}

/// A client that sends part of a request and stops gets 408 once
/// `request_timeout` has passed, and other clients are answered meanwhile.
#[test]
fn answers_others_while_a_slow_client_runs_out_of_time() {
    let Some(server) = start("slow") else {
        return;
    };

    let mut slow = connect(&server);
    slow.write_all(b"GET / HTTP/1.1\r\nHost: he").unwrap();

    let asked = Instant::now();
    let answer = exchange(&server, "GET /quick HTTP/1.1\r\nConnection: close\r\n\r\n");

    assert!(answer.contains("/quick"), "{answer}");
    assert!(asked.elapsed() < Duration::from_millis(500));

    let refused = read_all(&mut slow);

    assert!(
        refused.starts_with("HTTP/1.1 408 Request Timeout\r\n"),
        "{refused}"
    );
}

/// A connection with no request coming closes once `idle_timeout` passes.
#[test]
fn closes_a_connection_left_idle() {
    let Some(server) = start("idle") else {
        return;
    };

    let mut idle = connect(&server);
    let opened = Instant::now();

    assert_eq!(read_all(&mut idle), "");

    let waited = opened.elapsed();

    assert!(
        waited >= Duration::from_millis(1500) && waited < Duration::from_millis(2900),
        "closed after {waited:?}"
    );
}

/// A body sent in parts arrives whole, with the length `begin` promised,
/// and the connection stays open for the next request.
#[test]
fn sends_a_body_in_parts() {
    let Some(server) = start("parts") else {
        return;
    };

    let mut stream = connect(&server);

    stream.write_all(b"GET /stream HTTP/1.1\r\n\r\n").unwrap();

    let streamed = read_answer(&mut stream);

    assert!(streamed.contains("content-length: 13\r\n"), "{streamed}");
    assert!(streamed.ends_with("\r\n\r\none,two,three"), "{streamed}");

    stream
        .write_all(b"HEAD /stream HTTP/1.1\r\nConnection: close\r\n\r\n")
        .unwrap();

    let head = read_all(&mut stream);

    assert!(head.contains("content-length: 13\r\n"), "{head}");
    assert!(head.ends_with("\r\n\r\n"), "{head}");
}

/// A body that stops short of the length `begin` promised closes the
/// connection, so the client knows it's cut short.
#[test]
fn closes_a_connection_whose_body_stops_short() {
    let Some(server) = start("short") else {
        return;
    };

    let answer = exchange(&server, "GET /short HTTP/1.1\r\n\r\n");

    assert!(answer.contains("content-length: 13\r\n"), "{answer}");
    assert!(answer.ends_with("\r\n\r\none,"), "{answer}");
}

/// A response's body holds as many bytes as the target's `body_length`
/// says, more than a `Bytes` with no `Length` holds.
#[test]
fn sends_a_body_as_long_as_body_length_allows() {
    let Some(server) = start("long") else {
        return;
    };

    let answer = exchange(
        &server,
        "GET /large?4096 HTTP/1.1\r\nConnection: close\r\n\r\n",
    );

    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.contains("content-length: 4096\r\n"), "{answer}");
    assert!(answer.ends_with(&format!("\r\n\r\n{}", "x".repeat(4096))));
}

/// A check that fails while a task answers a request ends only that task:
/// its client gets a 500 and the connection closes, and the server goes on
/// answering others.
#[test]
fn answers_500_when_a_check_fails_and_goes_on() {
    let Some(server) = start("failing") else {
        return;
    };

    let failed = exchange(&server, "GET /large?5000 HTTP/1.1\r\n\r\n");

    assert_eq!(
        failed,
        "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    );

    let next = exchange(
        &server,
        "GET /large?3 HTTP/1.1\r\nConnection: close\r\n\r\n",
    );

    assert!(next.starts_with("HTTP/1.1 200 OK\r\n"), "{next}");
    assert!(next.ends_with("\r\n\r\nxxx"), "{next}");
}

/// A target with `processes = 2` runs the server in two processes, which
/// both answer requests on the one port.
#[test]
fn runs_in_as_many_processes_as_the_target_says() {
    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");
    let Some(server) = serving::start_target(&source, "server_processes", "processes", &[]) else {
        return;
    };

    for index in 0..20 {
        let answer = exchange(
            &server,
            &format!("GET /large?{index} HTTP/1.1\r\nConnection: close\r\n\r\n"),
        );

        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
        assert!(answer.ends_with(&"x".repeat(index)), "{answer}");
    }

    let running = Command::new("pgrep")
        .args(["-f", &format!("croft/processes/server {}", server.port)])
        .output()
        .expect("pgrep runs");
    let processes = String::from_utf8_lossy(&running.stdout).lines().count();

    assert_eq!(processes, 2, "{}", String::from_utf8_lossy(&running.stdout));
}

/// A target's `path_length` is the longest path a request may have: a
/// longer one gets 414, and a shorter one is answered.
#[test]
fn refuses_paths_longer_than_path_length() {
    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");
    let Some(server) = serving::start_target(&source, "server_path_length", "short", &[]) else {
        return;
    };

    let long = exchange(
        &server,
        "GET /seventeen-chars! HTTP/1.1\r\nConnection: close\r\n\r\n",
    );

    assert!(long.starts_with("HTTP/1.1 414 "), "{long}");

    let short = exchange(
        &server,
        "GET /sixteen-chars!! HTTP/1.1\r\nConnection: close\r\n\r\n",
    );

    assert!(short.starts_with("HTTP/1.1 200 OK\r\n"), "{short}");
}
