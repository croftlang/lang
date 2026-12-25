//! Measuring a program's code and static data by building it with the C
//! compiler a target names with `cc` in `croft.toml`, for `croft size`.
//! A GCC or Clang build is read with the `size` tool beside the compiler,
//! a z88dk build with the map file `zcc -m` writes, and a cc65 build with
//! the map file `cl65 -m` writes.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::compile::Output;
use crate::libraries;
use crate::optimise::optimise_options;

/// The program file a build for `croft size` writes, beside the C.
const PROGRAM_FILE: &str = "croft_size";

/// What the toolchain says the built program takes, in bytes, the C
/// library included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    /// The machine code and the constants kept with it.
    pub code: i64,
    /// Variables with starting values.
    pub data: i64,
    /// Variables that start at zero, which take memory but no room in the file.
    pub bss: i64,
}

/// Builds the C in `output` with `cc` and reads the sizes back. A target
/// that sets `optimise` is built with the options `croft run` gives for
/// it; one that doesn't is built with `cc` alone, as before.
pub fn measure(output: &Output, cc: &str) -> Result<Built, String> {
    let options = match output.optimise {
        Some(_) => optimise_options(cc, output.optimise).join(" "),
        None => String::new(),
    };

    let libraries = libraries::find(output, cc)?;

    let files: Vec<String> = (libraries.compile.iter().cloned())
        .chain(
            output
                .sources
                .iter()
                .chain(&output.native)
                .chain(&output.assembly)
                .map(|file| quoted(file)),
        )
        .collect();

    if is_z88dk(cc) {
        let program = format!("{PROGRAM_FILE}.bin");

        let links: Vec<&str> = (libraries.link.iter().map(String::as_str))
            .chain(math_library(cc, output.uses_float, output.uses_math))
            .collect();

        let arguments = format!(
            "{options} {} -m -o {program} {}",
            files.join(" "),
            links.join(" ")
        );

        build(output, cc, &arguments).map_err(|error| error + &libraries.note(&output.target))?;

        let map = output.folder.join(format!("{PROGRAM_FILE}.map"));
        let text = fs::read_to_string(&map).map_err(|error| {
            format!(
                "can't read the map `{}` from `{cc}`: {error}",
                map.display()
            )
        })?;

        return z88dk_sizes(&text).ok_or_else(|| {
            format!(
                "the map `{}` from `{cc}` doesn't say where the code ends",
                map.display()
            )
        });
    }

    if is_cc65(cc) {
        let map = format!("{PROGRAM_FILE}.map");

        let links: Vec<&str> = (libraries.link.iter().map(String::as_str))
            .chain(math_library(cc, output.uses_float, output.uses_math))
            .collect();

        let arguments = format!(
            "{options} {} -m {map} -o {PROGRAM_FILE}.prg {}",
            files.join(" "),
            links.join(" ")
        );

        build(output, cc, &arguments).map_err(|error| error + &libraries.note(&output.target))?;

        let map = output.folder.join(map);
        let text = fs::read_to_string(&map).map_err(|error| {
            format!(
                "can't read the map `{}` from `{cc}`: {error}",
                map.display()
            )
        })?;

        return cc65_sizes(&text).ok_or_else(|| {
            format!(
                "the map `{}` from `{cc}` has no segment list to read the sizes from",
                map.display()
            )
        });
    }

    let size_tool = size_tool(cc).ok_or_else(|| {
        format!(
            "can't tell how to measure a program built with `cc = \"{cc}\"`; name a compiler \
             ending in gcc, clang or cc, which have a `size` tool, or z88dk's `zcc` or cc65's \
             `cl65`, which write a map"
        )
    })?;

    // Libraries go after the files, since a linker only takes from a
    // library what the files before it still need.
    let links: Vec<&str> = (libraries.link.iter().map(String::as_str))
        .chain(math_library(cc, output.uses_float, output.uses_math))
        .collect();

    build(
        output,
        cc,
        &format!(
            "{options} {} -o {PROGRAM_FILE} {}",
            files.join(" "),
            links.join(" ")
        ),
    )
    .map_err(|error| error + &libraries.note(&output.target))?;

    let sizes = tool_output(output, &size_tool, &[PROGRAM_FILE])?;

    if let Some(built) = berkeley_sizes(&sizes) {
        return Ok(built);
    }

    // Apple's `size` prints whole pages by segment; `-m` lists each section.
    let sections = tool_output(output, &size_tool, &["-m", PROGRAM_FILE])?;

    mach_o_sizes(&sections)
        .ok_or_else(|| format!("can't read what `{size_tool}` printed:\n{sizes}"))
}

/// Whether `cc` runs z88dk's `zcc`, perhaps through another command such
/// as `docker run`.
pub fn is_z88dk(cc: &str) -> bool {
    cc.split_whitespace().any(|word| {
        Path::new(word)
            .file_name()
            .is_some_and(|name| name == "zcc")
    })
}

/// Whether `cc` runs cc65's `cl65`, perhaps through another command such
/// as `docker run`.
pub fn is_cc65(cc: &str) -> bool {
    cc.split_whitespace().any(|word| {
        Path::new(word)
            .file_name()
            .is_some_and(|name| name == "cl65")
    })
}

/// The option that links the math library `cc` needs for a program's
/// `Float`s, when it needs one. zsdcc calls z88dk's floating point library
/// for every sum, product and comparison of a `double`, so without it a
/// program with a `Float` doesn't link. Desktop compilers keep that
/// arithmetic in the C library, but Linux keeps `sqrt` in libm, so a program
/// that takes a square root needs `-lm` there. macOS keeps libm in the C
/// library and takes `-lm` all the same.
pub fn math_library(cc: &str, uses_float: bool, uses_math: bool) -> Option<&'static str> {
    let needed = match is_z88dk(cc) {
        true => uses_float,
        false => uses_math,
    };

    needed.then_some("-lm")
}

/// The `size` tool beside the compiler `cc` starts with:
/// `m68k-atari-mint-gcc` has `m68k-atari-mint-size`, and `cc`, `gcc` and
/// `clang` have `size`.
fn size_tool(cc: &str) -> Option<String> {
    let compiler = cc.split_whitespace().next()?;

    ["gcc", "clang", "cc"]
        .iter()
        .find_map(|name| compiler.strip_suffix(name))
        .filter(|prefix| prefix.is_empty() || prefix.ends_with(['-', '/', '\\']))
        .map(|prefix| format!("{prefix}size"))
}

/// Runs `cc` with `arguments` in the output folder, through the shell so
/// `cc` can hold options, quotes and `$PWD`.
fn build(output: &Output, cc: &str, arguments: &str) -> Result<(), String> {
    let line = format!("{cc} {arguments}");
    let built = shell(&line)
        .current_dir(&output.folder)
        .output()
        .map_err(|error| format!("can't run `{cc}`: {error}"))?;

    if built.status.success() {
        return Ok(());
    }

    Err(format!(
        "`{cc}` couldn't build the C in {}:\n{}{}",
        output.folder.display(),
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    ))
}

/// What `tool` prints for `arguments`, run in the output folder.
fn tool_output(output: &Output, tool: &str, arguments: &[&str]) -> Result<String, String> {
    let ran = Command::new(tool)
        .args(arguments)
        .current_dir(&output.folder)
        .output()
        .map_err(|error| format!("can't run `{tool}`: {error}"))?;

    if !ran.status.success() {
        return Err(format!(
            "`{tool}` failed:\n{}",
            String::from_utf8_lossy(&ran.stderr)
        ));
    }

    Ok(String::from_utf8_lossy(&ran.stdout).into_owned())
}

/// A command that runs `line` in the system's shell.
pub fn shell(line: &str) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", line]);

        return command;
    }

    let mut command = Command::new("sh");
    command.args(["-c", line]);

    command
}

/// `file` quoted for the shell when it holds anything but plain characters.
/// `sh` reads nothing inside single quotes, so `$` and backticks stay as
/// written, and a single quote in the name is closed, escaped and reopened.
/// Windows' `cmd` has no single quotes, so there it's double quoted.
pub fn quoted(file: &str) -> String {
    let plain = file
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "._-/".contains(character));

    if plain {
        return file.to_string();
    }

    if cfg!(windows) {
        return format!("\"{}\"", file.replace('"', "\\\""));
    }

    format!("'{}'", file.replace('\'', "'\\''"))
}

/// The sizes from GNU `size`'s table: a header naming `text`, `data` and
/// `bss`, then a row of numbers.
fn berkeley_sizes(printed: &str) -> Option<Built> {
    let mut lines = printed.lines();
    let header: Vec<&str> = lines.next()?.split_whitespace().collect();
    let row: Vec<&str> = lines.next()?.split_whitespace().collect();

    let column = |name: &str| {
        let at = header.iter().position(|heading| *heading == name)?;

        row.get(at)?.parse::<i64>().ok()
    };

    Some(Built {
        code: column("text")?,
        data: column("data")?,
        bss: column("bss")?,
    })
}

/// The sizes from Apple's `size -m`: each section under its segment. The
/// `__TEXT` segment's sections are code, zero-fill sections are bss, and
/// the rest of `__DATA` and `__DATA_CONST` is data.
fn mach_o_sizes(printed: &str) -> Option<Built> {
    let mut built = Built {
        code: 0,
        data: 0,
        bss: 0,
    };

    let mut segment = "";
    let mut found = false;

    for line in printed.lines() {
        if let Some(rest) = line.strip_prefix("Segment ") {
            segment = rest.split(':').next().unwrap_or("");

            continue;
        }

        let Some(rest) = line.trim().strip_prefix("Section ") else {
            continue;
        };

        let Some(bytes) = (rest.split(':').nth(1))
            .and_then(|after| after.split_whitespace().next())
            .and_then(|bytes| bytes.parse::<i64>().ok())
        else {
            continue;
        };

        found = true;

        if segment == "__TEXT" {
            built.code += bytes;

            continue;
        }

        if line.contains("zerofill") {
            built.bss += bytes;

            continue;
        }

        if segment.starts_with("__DATA") {
            built.data += bytes;
        }
    }

    found.then_some(built)
}

/// The sizes from a z88dk map: the code runs from where it's loaded,
/// `CRT_ORG_CODE`, to the end of the constants, then come data and bss.
fn z88dk_sizes(map: &str) -> Option<Built> {
    let address = |name: &str| {
        map.lines().find_map(|line| {
            let (symbol, rest) = line.split_once('=')?;

            if symbol.trim() != name {
                return None;
            }

            let hex = rest.trim().strip_prefix('$')?.split_whitespace().next()?;

            i64::from_str_radix(hex, 16).ok()
        })
    };

    let start = address("CRT_ORG_CODE").or_else(|| address("__CODE_head"))?;

    Some(Built {
        code: address("__ROMABLE_END_head")? - start,
        data: address("__DATA_END_head")? - address("__DATA_head")?,
        bss: address("__BSS_END_head")? - address("__BSS_head")?,
    })
}

/// A segment in a cc65 map's segment list.
struct Segment<'a> {
    /// Its name, such as `CODE`.
    name: &'a str,
    /// The address it starts at.
    start: i64,
    /// Its bytes.
    size: i64,
}

/// What a cc65 segment holds, as `croft size` counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Code and constants, loaded with the program.
    Code,
    /// Variables with starting values, loaded with the program.
    Data,
    /// Variables that start at zero, which take memory but no room in the file.
    Bss,
}

/// What the cc65 segment called `name` holds, or nothing when it isn't in
/// the program's memory: the zero page is the 6502's own first 256 bytes,
/// and the load address is only in the file. `DATA` and `INIT` are
/// variables, and any segment called BSS, or ending in it, is cleared.
/// The rest is loaded with the program as code or constants, as `CODE`,
/// `RODATA`, `STARTUP`, `LOWCODE`, `ONCE` and the C64's BASIC line that
/// starts it, `EXEHDR`, are.
fn cc65_part(name: &str) -> Option<Part> {
    match name {
        "ZEROPAGE" | "EXTZP" | "LOADADDR" => None,
        "DATA" | "INIT" => Some(Part::Data),
        _ if name.ends_with("BSS") => Some(Part::Bss),
        _ => Some(Part::Code),
    }
}

/// The segments in a cc65 map's segment list, under its heading and the
/// lines naming its columns: `CODE  000840  000D59  00051A  00001`, its
/// name, where it starts and ends, its size and its alignment, in hex.
fn cc65_segments(map: &str) -> Option<Vec<Segment<'_>>> {
    let mut lines = map
        .lines()
        .skip_while(|line| line.trim() != "Segment list:");
    lines.next()?;

    let rows = lines
        .skip_while(|line| !line.starts_with("Name"))
        .skip(2)
        .take_while(|line| !line.trim().is_empty());

    let segments = rows
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let [name, start, _, size, _] = words[..] else {
                return None;
            };

            Some(Segment {
                name,
                start: i64::from_str_radix(start, 16).ok()?,
                size: i64::from_str_radix(size, 16).ok()?,
            })
        })
        .collect::<Option<Vec<Segment>>>()?;

    (!segments.is_empty()).then_some(segments)
}

/// The sizes from a cc65 map's segment list. cc65 puts BSS over the code
/// that runs only once at the start, `ONCE`, so only the bytes of BSS past
/// what's loaded take memory of their own.
fn cc65_sizes(map: &str) -> Option<Built> {
    let segments = cc65_segments(map)?;

    let mut built = Built {
        code: 0,
        data: 0,
        bss: 0,
    };

    let loaded: Vec<(i64, i64)> = (segments.iter())
        .filter(|segment| matches!(cc65_part(segment.name), Some(Part::Code | Part::Data)))
        .map(|segment| (segment.start, segment.start + segment.size))
        .collect();

    for segment in &segments {
        match cc65_part(segment.name) {
            Some(Part::Code) => built.code += segment.size,
            Some(Part::Data) => built.data += segment.size,
            Some(Part::Bss) => {
                let end = segment.start + segment.size;
                let under: i64 = (loaded.iter())
                    .map(|(from, to)| (end.min(*to) - segment.start.max(*from)).max(0))
                    .sum();

                built.bss += segment.size - under;
            }
            None => {}
        }
    }

    Some(built)
}

/// Tests for reading sizes from each toolchain.
#[cfg(test)]
mod tests {
    use super::{
        berkeley_sizes, cc65_sizes, is_z88dk, mach_o_sizes, math_library, quoted, size_tool,
        z88dk_sizes, Built,
    };

    /// The map `cl65 -t c64 -m` wrote for a program that prints a line.
    const CL65_C64_MAP: &str = include_str!("../tests/maps/cl65_c64.map");

    /// Each compiler's `size` sits beside it, with the same prefix.
    #[test]
    fn finds_the_size_tool_beside_the_compiler() {
        assert_eq!(
            size_tool("m68k-atari-mint-gcc -O2"),
            Some("m68k-atari-mint-size".to_string())
        );
        assert_eq!(
            size_tool("/opt/bin/m68k-atari-mint-gcc"),
            Some("/opt/bin/m68k-atari-mint-size".to_string())
        );
        assert_eq!(size_tool("cc"), Some("size".to_string()));
        assert_eq!(size_tool("clang -Os"), Some("size".to_string()));
        assert_eq!(size_tool("docker run gcc"), None);
        assert_eq!(size_tool("tcc"), None);
    }

    /// A file name reaches the shell as written: plain ones as they are,
    /// anything else in single quotes, so `$`, backticks and quotes in it
    /// mean nothing to the shell.
    #[test]
    #[cfg(not(windows))]
    fn quotes_file_names_for_the_shell() {
        assert_eq!(quoted("program.c"), "program.c");
        assert_eq!(quoted("platform/z80-1_b.c"), "platform/z80-1_b.c");
        assert_eq!(quoted("a$HOME-b"), "'a$HOME-b'");
        assert_eq!(quoted("a`id`b"), "'a`id`b'");
        assert_eq!(quoted("my prog"), "'my prog'");
        assert_eq!(quoted("it's \"here\""), "'it'\\''s \"here\"'");
    }

    /// z88dk is found by its `zcc`, even run through Docker.
    #[test]
    fn spots_z88dk() {
        assert!(is_z88dk("zcc +zx -compiler=sdcc"));
        assert!(is_z88dk("docker run --rm z88dk/z88dk zcc +zx"));
        assert!(!is_z88dk("m68k-atari-mint-gcc"));
    }

    /// z88dk links its floating point library for a program with a `Float`,
    /// and other compilers keep floating point in their C library.
    #[test]
    fn links_z88dk_floating_point_only_for_a_float() {
        assert_eq!(
            math_library("zcc +zx -compiler=sdcc", true, false),
            Some("-lm")
        );
        assert_eq!(math_library("zcc +zx -compiler=sdcc", false, false), None);
        assert_eq!(math_library("m68k-atari-mint-gcc", true, false), None);
        assert_eq!(math_library("cc", true, false), None);
    }

    /// Linux keeps `sqrt` in libm, so a desktop build links it only for a
    /// program that takes a square root.
    #[test]
    fn links_the_math_library_for_a_square_root() {
        assert_eq!(math_library("cc", true, true), Some("-lm"));
        assert_eq!(
            math_library("m68k-atari-mint-gcc -O2", true, true),
            Some("-lm")
        );
        assert_eq!(
            math_library("zcc +zx -compiler=sdcc", true, true),
            Some("-lm")
        );
    }

    /// GNU `size` prints text, data and bss in a table.
    #[test]
    fn reads_gnu_size() {
        let printed = "   text\t   data\t    bss\t    dec\t    hex\tfilename\n  58152\t   1504\t   3824\t  63480\t   f7f8\tcroft_size\n";

        assert_eq!(
            berkeley_sizes(printed),
            Some(Built {
                code: 58152,
                data: 1504,
                bss: 3824
            })
        );
    }

    /// Apple's `size -m` lists sections by segment; zero-fill ones are bss.
    #[test]
    fn reads_apple_size() {
        let printed = "Segment __PAGEZERO: 4294967296 (zero fill) \nSegment __TEXT: 16384\n\tSection __text: 7288\n\tSection __cstring: 334\n\ttotal 7622\n\
                       Segment __DATA_CONST: 16384\n\tSection __got: 88\n\ttotal 88\nSegment __DATA: 16384\n\tSection __data: 8\n\tSection __common: 196 (zerofill)\n\
                       \tSection __bss: 706 (zerofill)\n\ttotal 910\nSegment __LINKEDIT: 16384\n";

        assert_eq!(
            mach_o_sizes(printed),
            Some(Built {
                code: 7622,
                data: 96,
                bss: 902
            })
        );
    }

    /// A z88dk map gives where each part starts and ends.
    #[test]
    fn reads_a_z88dk_map() {
        let map = "CRT_ORG_CODE                    = $8000 ; const, local, , zx82_crt0, , spec_crt0.asm:57\n\
                   __BSS_END_head                  = $A298 ; const, public, def, , ,\n\
                   __BSS_head                      = $9EC6 ; const, public, def, , ,\n\
                   __CODE_head                     = $80E0 ; const, public, def, , ,\n\
                   __DATA_END_head                 = $9EC6 ; const, public, def, , ,\n\
                   __DATA_head                     = $9EAF ; const, public, def, , ,\n\
                   __ROMABLE_END_head              = $9EAF ; const, public, def, , ,\n";

        assert_eq!(
            z88dk_sizes(map),
            Some(Built {
                code: 0x9EAF - 0x8000,
                data: 0x9EC6 - 0x9EAF,
                bss: 0xA298 - 0x9EC6
            })
        );
    }

    /// A cc65 map lists each segment with its size. The code is every
    /// segment the program is loaded with that isn't data: the BASIC line
    /// that starts it, the start-up code, the code, the constants and the
    /// code that runs once. Data is DATA and INIT. The zero page and the
    /// file's load address aren't in the program's memory, and BSS here
    /// sits wholly over the code that runs once, so it takes no more.
    #[test]
    fn reads_a_cc65_map() {
        assert_eq!(
            cc65_sizes(CL65_C64_MAP),
            Some(Built {
                code: 0x00C + 0x033 + 0x51A + 0x060 + 0x0A4,
                data: 0x071 + 0x02E,
                bss: 0
            })
        );
    }

    /// BSS past the end of what's loaded takes memory of its own.
    #[test]
    fn counts_the_bss_past_what_a_cc65_program_loads() {
        let map = CL65_C64_MAP.replace(
            "BSS                   000E59  000E5F  000007  00001",
            "BSS                   000E59  000FFF  0001A7  00001",
        );

        assert_eq!(cc65_sizes(&map).map(|built| built.bss), Some(0xFFF - 0xEFC));
    }

    /// A map with no segment list has nothing to read.
    #[test]
    fn needs_a_segment_list_in_a_cc65_map() {
        assert_eq!(cc65_sizes("Modules list:\n-------------\n"), None);
    }
}
