//! The headers std.http's CurlHttp keeps, against a small server the test
//! runs itself. Skipped where there is no C compiler or no libcurl to build
//! against.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use support::{compile, generate, has_c_compiler};

/// Answers one request with a short header, a header whose name is longer
/// than 64 characters and one whose value is longer than `HEADER_LENGTH`,
/// three cookies with the name written two ways and the middle one too
/// long, and a header that comes twice with values too long to join into
/// one.
fn serve(listener: TcpListener) {
    let (mut stream, _) = listener.accept().expect("a connection");
    let mut request = Vec::new();
    let mut buffer = [0; 1024];

    while !String::from_utf8_lossy(&request).contains("\r\n\r\n") {
        let read = stream.read(&mut buffer).expect("a request");
        request.extend_from_slice(&buffer[..read]);
    }

    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-Short: short\r\nX-{}: v\r\n\
         X-Long: {}\r\nSet-Cookie: a=1\r\nSet-Cookie: long={}\r\nset-cookie: b=2\r\n\
         X-Full: {}\r\nX-Full: {}\r\nConnection: close\r\n\r\nok",
        "n".repeat(1100),
        "v".repeat(1100),
        "c".repeat(300),
        "f".repeat(200),
        "g".repeat(200)
    );

    stream.write_all(reply.as_bytes()).expect("an answer");
}

/// A header whose name is longer than 64 characters or whose value is
/// longer than `HEADER_LENGTH` is left out rather than cut short; the rest
/// are kept. A header that comes more than once is kept
/// once, its values joined with ", " in the order they came, and a value
/// that won't fit beside the ones before it is left out. Each `set-cookie`
/// value is also kept on its own in `cookies`, in the order they came.
#[test]
fn leaves_out_headers_longer_than_they_can_be_and_joins_repeated_ones() {
    print_headers("http_headers", |text| text);
}

/// The headers in a program whose header maps have room for more than 32
/// entries, and so a hash index, which CurlHttp fills once it has kept them:
/// each is found by name as in a program with small maps.
#[test]
fn finds_headers_in_a_map_with_a_hash_index() {
    print_headers("http_headers_indexed", |text| {
        text.replace(
            "import { join } from std.text",
            "import { join } from std.text\n  import { Map } from std.collections\n  import { HEADER_LENGTH } from std.http",
        )
        .replace(
            "      let page = Http.get(\"http://SERVER/headers\", [:])?",
            "import { get } from std.http\n\n      let page = get(\"http://SERVER/headers\", [:])?\n      \
             let wide: Map<String where Length(0, 64), String where Length(0, HEADER_LENGTH)> where Length(0, 40) = page.headers\n      \
             wide = wide.set(\"x-short\", wide.get(\"x-short\").unwrap_or(\"none\"))",
        )
    });
}

/// Builds the `http_headers` program, after `change` on its source, as
/// `name`, runs it against `serve`, and checks what it prints.
fn print_headers(name: &str, change: fn(String) -> String) {
    if !has_c_compiler() {
        return;
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address").to_string();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/http_headers");
    let folder = std::env::temp_dir().join(format!("croft_{name}_source_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    for file in ["croft.toml", "headers.croft"] {
        let text = fs::read_to_string(source.join(file)).unwrap();
        fs::write(folder.join(file), change(text).replace("SERVER", &address)).unwrap();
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
        return;
    }

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let server = thread::spawn(move || serve(listener));

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    server.join().expect("the server ends");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        format!(
            "content-length,x-short,set-cookie,x-full,connection\nshort\nnone\na=1, b=2\n{}\na=1|b=2\n",
            "f".repeat(200)
        )
    );

    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(folder).ok();
}
