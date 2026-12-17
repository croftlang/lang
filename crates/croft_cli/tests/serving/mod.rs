//! Running a server program for a test: building it with `croft run` in a
//! folder of its own, on a free port, and talking to it over sockets.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long building and starting the server may take.
const START_LIMIT: Duration = Duration::from_secs(120);

/// Whether a C compiler named `cc` is installed.
fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// A server program, running on `port` until it's dropped.
pub struct Running {
    child: Child,
    /// The port it listens on.
    pub port: u16,
    /// The folder the project was copied into and runs in.
    #[allow(dead_code)]
    pub folder: PathBuf,
}

impl Drop for Running {
    /// Stops `croft run` and the server it started, which share a process
    /// group: stopping `croft run` alone would leave the server running.
    fn drop(&mut self) {
        Command::new("kill")
            .args(["-9", &format!("-{}", self.child.id())])
            .status()
            .ok();
        self.child.wait().ok();
        fs::remove_dir_all(&self.folder).ok();
    }
}

/// Copies the folder `from` into `to`, with everything in it.
fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();

    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let copy = to.join(path.file_name().unwrap());

        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                copy_folder(&path, &copy);
            }
        } else {
            fs::copy(&path, copy).unwrap();
        }
    }
}

/// Every port `free_port` has given to a test in this process.
static PORTS_GIVEN: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// A port nothing listens on, which no other test in this process has
/// been given. The listener that finds one is closed at once, so the
/// machine may hand the same port to another test's listener before this
/// test's server has been built and opened it. Both servers would then try
/// the port, one of them couldn't listen, and both tests would talk to the
/// other, which answers to its own settings and stops when its own test
/// ends. So a port is only given out once.
///
/// And a child that another test's thread forks while the listener is open
/// keeps a copy until the child runs its own program, and that copy takes
/// connections meanwhile. A server started on the port would then seem to
/// have started, and requests would go to the copy, to be refused or
/// dropped once it closes. So a port is only given back once connecting to
/// it is refused, which means every copy has closed, and one still taken
/// after a second is passed over.
fn free_port() -> u16 {
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();

        let mut given = PORTS_GIVEN.lock().unwrap();

        if given.contains(&port) {
            continue;
        }

        given.push(port);
        drop(given);

        let picked = Instant::now();

        while picked.elapsed() < Duration::from_secs(1) {
            if TcpStream::connect(("127.0.0.1", port)).is_err() {
                return port;
            }

            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Builds the project in `source` in a folder of its own for the test
/// `name`, and runs it with a free port as its first argument, followed by
/// `arguments`. None when there's no C compiler.
pub fn start(source: &Path, name: &str, arguments: &[&str]) -> Option<Running> {
    start_target(source, name, "desktop", arguments)
}

/// The same, for the target named `target`.
pub fn start_target(
    source: &Path,
    name: &str,
    target: &str,
    arguments: &[&str],
) -> Option<Running> {
    if !has_c_compiler() {
        eprintln!("skipping: no C compiler named `cc`");
        return None;
    }

    let folder = std::env::temp_dir().join(format!("croft_cli_{name}_{}", std::process::id()));

    fs::remove_dir_all(&folder).ok();
    copy_folder(source, &folder);

    let port = free_port();

    let child = Command::new(env!("CARGO_BIN_EXE_croft"))
        .process_group(0)
        .current_dir(&folder)
        .arg("run")
        .arg(".")
        .args(["--target", target])
        .arg("--")
        .arg(port.to_string())
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("croft runs");

    let running = Running {
        child,
        port,
        folder,
    };

    let started = Instant::now();

    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(started.elapsed() < START_LIMIT, "the server didn't start");
        std::thread::sleep(Duration::from_millis(50));
    }

    Some(running)
}

/// A connection to the server, which gives up reading after three seconds.
pub fn connect(server: &Running) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
}

/// Everything the server sends on `stream` until it closes it. When the
/// read fails before anything comes, it says why instead, so a test that
/// gets no answer shows whether the connection was reset or the three
/// seconds ran out. What came before a failure is kept: a server that
/// refuses a request it hasn't read all of answers, then closes, and the
/// close can reset the connection after the answer has arrived.
pub fn read_all(stream: &mut TcpStream) -> String {
    let mut read = Vec::new();

    match stream.read_to_end(&mut read) {
        Err(error) if read.is_empty() => format!("<no answer: {:?}>", error.kind()),
        _ => String::from_utf8_lossy(&read).into_owned(),
    }
}

/// Sends `request` on a new connection and gives back everything the
/// server sends until it closes the connection.
pub fn exchange(server: &Running, request: &str) -> String {
    let mut stream = connect(server);
    stream.write_all(request.as_bytes()).unwrap();
    read_all(&mut stream)
}

/// One whole answer read from `stream`: its head, and as much body as its
/// `content-length` says.
#[allow(dead_code)]
pub fn read_answer(stream: &mut TcpStream) -> String {
    let mut read = Vec::new();
    let mut byte = [0u8; 1];

    while !read.ends_with(b"\r\n\r\n") {
        assert_eq!(stream.read(&mut byte).unwrap(), 1, "the connection closed");
        read.push(byte[0]);
    }

    let head = String::from_utf8_lossy(&read).into_owned();
    let length: usize = (head.lines())
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |length| length.trim().parse().unwrap());

    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).unwrap();

    head + &String::from_utf8_lossy(&body)
}
