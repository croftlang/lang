//! How a target lays out memory, for `croft size` and hover sizes: the bytes
//! a pointer takes and how values and structs are aligned. It's worked out
//! from the target's C compiler by name, without running it, so the editor
//! stays fast and works offline. Each setting `croft.toml` writes wins.

/// How a machine lays out memory: what `pointer_size`, `alignment` and
/// `struct_alignment` mean in `croft.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// The bytes a pointer takes.
    pub pointer_size: u8,
    /// The most bytes a value is aligned to: a value starts at a multiple
    /// of its own size or this, whichever is less.
    pub alignment: u8,
    /// The least bytes a struct is aligned to, even when its fields need less.
    pub struct_alignment: u8,
}

impl Layout {
    /// The Z80 and 6502: 2-byte pointers and no padding, as z88dk and SDCC
    /// lay them out. It's also the layout for a compiler Croft doesn't know.
    pub const Z80: Layout = Layout::new(2, 1, 1);

    /// The 68000, as GCC lays it out for the Atari ST: 4-byte pointers,
    /// values of 2 bytes or more at even addresses, and every struct an
    /// even size.
    pub const M68000: Layout = Layout::new(4, 2, 2);

    /// A 64-bit machine (x86-64 and ARM64, on Linux, macOS and Windows).
    const SIXTY_FOUR_BIT: Layout = Layout::new(8, 8, 1);

    /// 32-bit x86 on Linux and the other System V systems, where 8-byte
    /// numbers sit on 4-byte boundaries.
    const X86_SYSTEM_V: Layout = Layout::new(4, 4, 1);

    /// A 32-bit machine that puts 8-byte numbers on 8-byte boundaries:
    /// 32-bit ARM, WebAssembly, and 32-bit x86 on Windows.
    const THIRTY_TWO_BIT: Layout = Layout::new(4, 8, 1);

    /// A layout from its three sizes.
    const fn new(pointer_size: u8, alignment: u8, struct_alignment: u8) -> Layout {
        Layout {
            pointer_size,
            alignment,
            struct_alignment,
        }
    }

    /// The most a string, `Bytes`, list, map or set holds on this machine
    /// when the target doesn't set `max_length`: 65535 on the Z80 and the
    /// 68000, whose programs keep lengths in 16 bits to save memory, and the
    /// largest `Int` on 32-bit and 64-bit machines.
    pub fn max_length(self) -> u32 {
        if self == Layout::Z80 || self == Layout::M68000 {
            return super::MAX_LENGTH_IN_16_BITS;
        }

        super::LARGEST_MAX_LENGTH
    }

    /// The layout of the machine Croft itself runs on, which the host's own
    /// C compiler (`cc`, `clang`, `gcc`) shares: Rust lays out a pointer,
    /// a 64-bit number and a C struct of one byte the way that compiler does.
    pub fn host() -> Layout {
        /// A C struct holding one byte.
        #[repr(C)]
        struct OneByte(u8);

        Layout::new(
            std::mem::size_of::<usize>() as u8,
            std::mem::align_of::<u64>() as u8,
            std::mem::align_of::<OneByte>() as u8,
        )
    }
}

/// Where a target's layout comes from, for `croft size` to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutSource {
    /// The compiler the layout is worked out for, such as
    /// `m68k-atari-mint-gcc`, or nothing when the target has no `cc` and
    /// the default compiler, `cc`, builds it.
    pub compiler: Option<String>,
    /// Whether Croft knows how that compiler lays out memory. When it
    /// doesn't, whatever `croft.toml` leaves out is a Z80's.
    pub known: bool,
    /// The layout settings the target writes in `croft.toml`, in the order
    /// `pointer_size`, `alignment`, `struct_alignment`.
    pub written: Vec<&'static str>,
}

/// The compiler a target's `cc` names, as `croft size` shows it, and how it
/// lays out memory when Croft knows. No `cc` means the host's own `cc`.
pub fn compiler_layout(cc: Option<&str>) -> (Option<String>, Option<Layout>) {
    let Some(cc) = cc else {
        return (None, Some(Layout::host()));
    };

    let words: Vec<&str> = cc.split_whitespace().collect();

    let Some(at) = compiler_word(&words) else {
        return (words.first().map(|word| base_name(word).to_string()), None);
    };

    let name = base_name(words[at]);

    // Clang asked to build for another machine says which.
    if let Some(triple) = target_flag(&words[at + 1..]) {
        return (
            Some(format!("{name} --target={triple}")),
            machine_layout(triple),
        );
    }

    (Some(name.to_string()), named_layout(name))
}

/// The assembler a target's `cc` runs on the assembly files it's given,
/// as far as Croft can tell from the compiler's name, which decides the
/// syntax `USES_FILE` is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assembler {
    /// cc65's, which `cl65` runs: `CROFT_USES_beep_now = 1`.
    Ca65,
    /// The GNU assembler, or Clang's, which takes the same lines, run by
    /// gcc, clang and cross-compilers such as `m68k-atari-mint-gcc`:
    /// `.set CROFT_USES_beep_now, 1`.
    Gas,
    /// z88dk's, which `zcc` runs: `DEFC CROFT_USES_beep_now = 1`.
    Z80asm,
}

/// The assembler the compiler a target's `cc` names runs, or `None` when
/// Croft doesn't know the compiler. No `cc` means the host's own `cc`,
/// which runs gas or Clang's assembler.
pub fn assembler(cc: Option<&str>) -> Option<Assembler> {
    let Some(cc) = cc else {
        return Some(Assembler::Gas);
    };

    let words: Vec<&str> = cc.split_whitespace().collect();
    let name = base_name(words.get(compiler_word(&words)?)?);

    match name {
        "cl65" => Some(Assembler::Ca65),
        "zcc" => Some(Assembler::Z80asm),
        _ if is_host_compiler(name) || cross_triple(name).is_some() => Some(Assembler::Gas),
        _ => None,
    }
}

/// Whether the compiler a target's `cc` names builds programs for this
/// machine: no `cc`, or a host compiler such as `cc`, `gcc-13` or `clang`
/// run directly, not in a container and not asked to build for another
/// machine. Only then can pkg-config, which describes this machine's
/// libraries, say where a C library is.
pub fn builds_for_host(cc: Option<&str>) -> bool {
    let Some(cc) = cc else {
        return true;
    };

    let words: Vec<&str> = cc.split_whitespace().collect();

    let Some(at) = compiler_word(&words) else {
        return false;
    };

    let in_container = words[..at]
        .iter()
        .any(|word| matches!(base_name(word), "docker" | "podman"));

    !in_container
        && is_host_compiler(base_name(words[at]))
        && target_flag(&words[at + 1..]).is_none()
}

/// Whether the compiler a target's `cc` names builds programs for WASI,
/// WebAssembly with the system interface: the compiler is asked for a
/// `wasm32-wasi` machine, or its name or path says so, as wasi-sdk's
/// `/opt/wasi-sdk/bin/clang` and `wasm32-wasi-clang` do.
pub fn builds_for_wasi(cc: Option<&str>) -> bool {
    let Some(cc) = cc else {
        return false;
    };

    let words: Vec<&str> = cc.split_whitespace().collect();

    let Some(at) = compiler_word(&words) else {
        return false;
    };

    let triple = target_flag(&words[at + 1..]).unwrap_or(words[at]);

    triple.contains("wasi") || words[at].contains("wasi")
}

/// Where the compiler is among the words of `cc`: the first word, after any
/// `NAME=value` settings and tools that run the compiler (`env`, `ccache`).
/// A container (`docker run ... zcc`) runs the first compiler Croft knows.
fn compiler_word(words: &[&str]) -> Option<usize> {
    let mut at = 0;

    while let Some(word) = words.get(at) {
        let name = base_name(word);
        let is_setting = word.contains('=') && !word.starts_with('-');

        if is_setting || matches!(name, "env" | "ccache" | "sccache" | "distcc") {
            at += 1;
            continue;
        }

        if matches!(name, "docker" | "podman") {
            return (at + 1..words.len())
                .find(|&inside| named_layout(base_name(words[inside])).is_some());
        }

        return Some(at);
    }

    None
}

/// The last part of a path, `gcc` in `/usr/bin/gcc`.
fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The machine a `--target=T`, `--target T` or `-target T` flag names.
fn target_flag<'a>(flags: &[&'a str]) -> Option<&'a str> {
    flags.iter().enumerate().find_map(|(at, flag)| {
        if let Some(triple) = flag.strip_prefix("--target=") {
            return Some(triple);
        }

        if matches!(*flag, "--target" | "-target") {
            return flags.get(at + 1).copied();
        }

        None
    })
}

/// Whether `name` is the host's own compiler: `cc`, `gcc`, `clang` and
/// their versioned names such as `gcc-13`.
fn is_host_compiler(name: &str) -> bool {
    ["cc", "c89", "c99", "gcc", "clang"].iter().any(|host| {
        let versioned = name
            .strip_prefix(host)
            .and_then(|rest| rest.strip_prefix('-'));

        name == *host
            || versioned.is_some_and(|version| version.starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// How the compiler called `name` lays out memory, when Croft knows: the
/// host's own compilers lay it out as the host does, z88dk and SDCC as a
/// Z80, cc65's `cl65` as a 6502, which is laid out the same, and a
/// cross-compiler (`m68k-atari-mint-gcc`) as the machine at the front of
/// its name.
fn named_layout(name: &str) -> Option<Layout> {
    if is_host_compiler(name) {
        return Some(Layout::host());
    }

    if matches!(name, "zcc" | "sdcc" | "zsdcc" | "sccz80" | "cl65") {
        return Some(Layout::Z80);
    }

    machine_layout(cross_triple(name)?)
}

/// The machine a cross-compiler's name starts with, `m68k-atari-mint` in
/// `m68k-atari-mint-gcc`, perhaps with a version after it.
fn cross_triple(name: &str) -> Option<&str> {
    ["-gcc", "-clang", "-cc"].iter().find_map(|suffix| {
        let (triple, version) = name.rsplit_once(suffix)?;
        let is_version = version.is_empty() || version.starts_with('-');

        is_version.then_some(triple)
    })
}

/// How the machine a target triple starts with lays out memory, such as
/// `x86_64` in `x86_64-w64-mingw32`, when Croft knows. Each was checked
/// against the compiler's own `sizeof`.
fn machine_layout(triple: &str) -> Option<Layout> {
    let machine = triple.split('-').next().unwrap_or(triple);
    let is_windows = ["mingw", "windows", "cygwin"]
        .iter()
        .any(|system| triple.contains(system));

    match machine {
        "x86_64" | "amd64" | "aarch64" | "arm64" | "arm64e" | "wasm64" => {
            Some(Layout::SIXTY_FOUR_BIT)
        }
        "i386" | "i486" | "i586" | "i686" | "x86" if is_windows => Some(Layout::THIRTY_TWO_BIT),
        "i386" | "i486" | "i586" | "i686" | "x86" => Some(Layout::X86_SYSTEM_V),
        "wasm32" => Some(Layout::THIRTY_TWO_BIT),
        "m68k" => Some(Layout::M68000),
        "z80" => Some(Layout::Z80),
        _ if machine.starts_with("arm") || machine.starts_with("thumb") => {
            Some(Layout::THIRTY_TWO_BIT)
        }
        _ => None,
    }
}
