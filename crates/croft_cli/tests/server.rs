//! `std.http`'s `Server` through `SocketServer`, driven over real sockets.
//! POSIX only, like the adapter.
//! The program in `tests/server` answers each request with what it read,
//! and its target's timeouts are a second or two, so slow clients are
//! quick to test.

#![cfg(unix)]

mod serving;

use std::io::{Read, Write};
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

/// A request's body holds up to `std.http.REQUEST_BODY_LENGTH` bytes, 64
/// unless the target sets it: a body of 64 bytes reaches the program, and
/// one of 65 gets 413 from the server itself.
#[test]
fn reads_request_bodies_up_to_request_body_length() {
    let Some(server) = start("request_bodies") else {
        return;
    };

    let body = "b".repeat(64);
    let posted = exchange(
        &server,
        &format!("POST /notes HTTP/1.1\r\nContent-Length: 64\r\nConnection: close\r\n\r\n{body}"),
    );

    assert!(
        posted.ends_with(&format!("POST\n/notes\n\n-\n{body}")),
        "{posted}"
    );

    let refused = exchange(
        &server,
        &format!("POST /notes HTTP/1.1\r\nContent-Length: 65\r\nConnection: close\r\n\r\n{body}b"),
    );

    assert!(
        refused.starts_with("HTTP/1.1 413 Content Too Large\r\n"),
        "{refused}"
    );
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

/// A client sending a request far too long, as most clients do, sends all
/// of it before it reads the answer. The server refuses it with most of it
/// still to come, and it must take the rest before it closes: closing with
/// bytes unread resets the connection, so the client's next write fails
/// and it never reads the 413 or 431 waiting for it.
#[test]
fn refuses_a_long_request_without_losing_the_answer() {
    let Some(server) = start("refuses_long") else {
        return;
    };

    let filler = "a".repeat(128 * 1024);
    let requests = [
        (
            format!(
                "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n{filler}",
                filler.len()
            ),
            "413 Content Too Large",
        ),
        (
            format!("GET / HTTP/1.1\r\nX-Long: {filler}\r\n\r\n"),
            "431 Request Header Fields Too Large",
        ),
    ];

    for (request, status) in requests {
        let mut stream = connect(&server);
        let (first, rest) = request.as_bytes().split_at(request.len() / 2);

        stream.write_all(first).unwrap();
        std::thread::sleep(Duration::from_millis(100));

        // Others are answered while the server waits for the rest.
        let other = exchange(&server, "GET /echo HTTP/1.1\r\nConnection: close\r\n\r\n");

        assert!(other.starts_with("HTTP/1.1 200 OK\r\n"), "{other}");

        let sent = stream.write_all(rest);

        assert!(sent.is_ok(), "{status}: sending the rest failed: {sent:?}");

        let answer = read_all(&mut stream);

        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}\r\n")),
            "{status} got {answer:?}"
        );
    }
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

/// The server processes of `server`, as pairs of a process and the
/// process that started it.
fn server_processes(server: &Running, target: &str) -> Vec<(u32, u32)> {
    let found = Command::new("pgrep")
        .args(["-f", &format!("croft/{target}/server {}", server.port)])
        .output()
        .expect("pgrep runs");

    String::from_utf8_lossy(&found.stdout)
        .lines()
        .filter_map(|line| {
            let process: u32 = line.trim().parse().ok()?;
            let parent = Command::new("ps")
                .args(["-o", "ppid=", "-p", &process.to_string()])
                .output()
                .ok()?;
            let parent: u32 = String::from_utf8_lossy(&parent.stdout)
                .trim()
                .parse()
                .ok()?;
            Some((process, parent))
        })
        .collect()
}

/// The workers among `processes`: those started by another server process.
fn workers(processes: &[(u32, u32)]) -> Vec<u32> {
    processes
        .iter()
        .filter(|(_, parent)| processes.iter().any(|(process, _)| process == parent))
        .map(|(process, _)| *process)
        .collect()
}

/// A target with `processes = 2` runs the server in two workers, started by
/// a first process that only looks after them, and both answer requests on
/// the one port.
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

    let processes = server_processes(&server, "processes");

    assert_eq!(processes.len(), 3, "{processes:?}");
    assert_eq!(workers(&processes).len(), 2, "{processes:?}");
}

/// A worker that's killed is replaced, and the server keeps answering.
#[test]
fn replaces_a_worker_that_is_killed() {
    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");
    let Some(server) = serving::start_target(&source, "server_replaced", "processes", &[]) else {
        return;
    };

    let before = workers(&server_processes(&server, "processes"));
    assert_eq!(before.len(), 2, "{before:?}");

    Command::new("kill")
        .args(["-9", &before[0].to_string()])
        .status()
        .expect("kill runs");

    let mut after = Vec::new();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        after = workers(&server_processes(&server, "processes"));
        if after.len() == 2 && !after.contains(&before[0]) {
            break;
        }
    }

    assert_eq!(after.len(), 2, "{after:?}");
    assert!(!after.contains(&before[0]), "{before:?} {after:?}");

    for _ in 0..10 {
        let answer = exchange(&server, "GET /again HTTP/1.1\r\nConnection: close\r\n\r\n");
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    }
}

/// A connection whose task fails before it reads is closed once the
/// request timeout has passed, though nothing else happens on the server.
#[test]
fn closes_a_connection_no_task_reads() {
    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");
    let Some(server) = serving::start_target(&source, "server_unread", "unread", &[]) else {
        return;
    };

    let mut stream = connect(&server);
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("a read timeout");
    let started = Instant::now();
    let mut answer = Vec::new();
    let read = stream.read_to_end(&mut answer);

    assert!(
        read.is_ok(),
        "the server should close the connection: {read:?}"
    );
    assert!(answer.is_empty(), "{}", String::from_utf8_lossy(&answer));
    let waited = started.elapsed().as_secs_f64();
    assert!((0.9..3.5).contains(&waited), "closed after {waited} s");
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

/// A request's header keeps a value of up to `header_length` characters,
/// 256 when the target doesn't say, far longer than a string with no
/// `Length`. The adapter leaves out a longer one, so the program never
/// sees it cut short.
#[test]
fn keeps_header_values_as_long_as_header_length_allows() {
    let name_of = |server: &Running, length: usize| {
        let request = format!(
            "GET /echo HTTP/1.1\r\nX-Name: {}\r\nConnection: close\r\n\r\n",
            "n".repeat(length)
        );
        let answer = exchange(server, &request);
        let body = answer.split("\r\n\r\n").nth(1).unwrap_or_default();
        body.lines().nth(3).unwrap_or_default().to_string()
    };

    if let Some(server) = start("header_length") {
        assert_eq!(name_of(&server, 200), "n".repeat(200));
        assert_eq!(name_of(&server, 256), "n".repeat(256));
        assert_eq!(name_of(&server, 257), "-");
    }

    let source: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/server");
    let Some(short) = serving::start_target(&source, "server_header_length_short", "short", &[])
    else {
        return;
    };

    assert_eq!(name_of(&short, 40), "n".repeat(40));
    assert_eq!(name_of(&short, 41), "-");
}
