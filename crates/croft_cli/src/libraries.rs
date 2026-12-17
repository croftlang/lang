//! The C libraries a program is linked with, and where the C compiler finds
//! them: the target's own `libraries` from `croft.toml`, and those the
//! standard adapters it binds need, such as libcurl for `CurlHttp`.
//!
//! A target that sets `include_folders` or `library_folders` is built with
//! those folders. Otherwise, when its compiler builds for this machine,
//! pkg-config is asked about each library, first by its name and then with
//! `lib` in front, since libpq's is `libpq` and libcurl's is `libcurl`. A
//! library that nothing describes is linked by name alone, and the linker
//! looks in its usual folders.
//!
//! A library's headers are given to GCC and Clang as system headers, with
//! `-isystem`, so warnings in them, such as `-pedantic` ones in libpq's,
//! aren't shown for every build. z88dk's `zcc` only takes `-I`.

use std::env;
use std::path::PathBuf;
use std::process::Command;

use croft_analysis::manifest::builds_for_host;

use crate::compile::Output;
use crate::measure::{is_z88dk, quoted};

/// The options that build and link a program with its C libraries.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Libraries {
    /// Options for the C compiler, given for every C file, such as
    /// `-isystem /opt/homebrew/opt/libpq/include`.
    pub compile: Vec<String>,
    /// Options for the linker, given after the object files, such as `-lpq`.
    pub link: Vec<String>,
    /// The libraries linked by name alone, because nothing said where they
    /// are. A build that fails names them, since one may be missing.
    pub unplaced: Vec<String>,
}

impl Libraries {
    /// What to add to a failed build's error when a library was linked by
    /// name alone: that Croft didn't find it, and the settings that say
    /// where it is. Nothing when every library was found.
    pub fn note(&self, target: &str) -> String {
        let names: Vec<String> = (self.unplaced.iter())
            .map(|name| format!("`{name}`"))
            .collect();

        let (named, elsewhere) = match &names[..] {
            [] => return String::new(),
            [only] => (format!("the C library {only} is"), "it's"),
            [first @ .., last] => (
                format!("the C libraries {} and {last} are", first.join(", ")),
                "one is",
            ),
        };

        format!(
            "\nCroft didn't find where {named} installed, so the linker looked in its usual folders. If {elsewhere} somewhere else, set `include_folders` and `library_folders` on target `{target}` in croft.toml."
        )
    }
}

/// What pkg-config says one library needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    /// The options for compiling C that uses it, such as `-I...`.
    pub compile: String,
    /// The options for linking it, such as `-L... -lpq`.
    pub link: String,
}

/// The options that build and link the program in `output` with its C
/// libraries, for the C compiler `compiler`. Fails when a folder the
/// target names isn't there.
pub fn find(output: &Output, compiler: &str) -> Result<Libraries, String> {
    let settings = [
        ("include_folders", &output.include_folders),
        ("library_folders", &output.library_folders),
    ];

    for (setting, folders) in settings {
        if let Some(missing) = folders.iter().find(|folder| !folder.is_dir()) {
            return Err(format!(
                "`{}` in `{setting}` for target `{}` isn't a folder",
                missing.display(),
                output.target
            ));
        }
    }

    let asks = builds_for_host(output.cc.as_deref());

    Ok(place(
        &output.libraries,
        &output.include_folders,
        &output.library_folders,
        !is_z88dk(compiler),
        |name| asks.then(|| pkg_config(name)).flatten(),
    ))
}

/// The options for `names`, found in `include_folders` and
/// `library_folders` when either is set, or else by `describe`, which
/// asks pkg-config about one library. With `system_headers`, each header
/// folder is given with `-isystem` in place of `-I`.
pub fn place(
    names: &[String],
    include_folders: &[PathBuf],
    library_folders: &[PathBuf],
    system_headers: bool,
    describe: impl Fn(&str) -> Option<Described>,
) -> Libraries {
    let mut libraries = Libraries::default();

    let header = |folder: &str| match system_headers {
        true => format!("-isystem {folder}"),
        false => format!("-I{folder}"),
    };

    let includes =
        (include_folders.iter()).map(|path| header(&quoted(&path.display().to_string())));
    let links = (library_folders.iter()).map(|path| quoted(&format!("-L{}", path.display())));

    libraries.compile.extend(includes);
    libraries.link.extend(links);

    let named = !include_folders.is_empty() || !library_folders.is_empty();

    for name in names {
        let described = match named {
            true => None,
            false => describe(name).or_else(|| {
                let prefixed = format!("lib{name}");
                (!name.starts_with("lib"))
                    .then(|| describe(&prefixed))
                    .flatten()
            }),
        };

        let Some(described) = described else {
            add(&mut libraries.link, [format!("-l{name}")]);

            if !named {
                libraries.unplaced.push(name.clone());
            }

            continue;
        };

        let compile = words(&described.compile).into_iter().map(|word| {
            match word.strip_prefix("-I").filter(|folder| !folder.is_empty()) {
                Some(folder) => header(folder),
                None => word,
            }
        });

        add(&mut libraries.compile, compile);
        add(&mut libraries.link, words(&described.link));
    }

    libraries
}

/// Adds each option to `options` that isn't there already, since two
/// libraries pkg-config describes often share a folder.
fn add(options: &mut Vec<String>, more: impl IntoIterator<Item = String>) {
    for option in more {
        if !options.contains(&option) {
            options.push(option);
        }
    }
}

/// The options in what pkg-config printed. They go on the shell line as
/// written, so a space pkg-config escaped stays escaped.
fn words(printed: &str) -> Vec<String> {
    printed.split_whitespace().map(str::to_string).collect()
}

/// What pkg-config says the library `name` needs, or `None` when it
/// doesn't know it or isn't installed. `PKG_CONFIG` names another
/// pkg-config, as it does for other build tools.
fn pkg_config(name: &str) -> Option<Described> {
    let tool = env::var("PKG_CONFIG").unwrap_or_else(|_| "pkg-config".to_string());

    let ask = |option: &str| {
        let output = Command::new(&tool).args([option, name]).output().ok()?;

        (output.status.success()).then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    };

    Some(Described {
        link: ask("--libs")?,
        compile: ask("--cflags")?,
    })
}

/// Tests for placing libraries.
#[cfg(test)]
mod tests {
    use super::*;

    /// Says what pkg-config would for libpq and nothing else.
    fn knows_libpq(name: &str) -> Option<Described> {
        (name == "libpq").then(|| Described {
            compile: "-I/opt/pq/include\n".to_string(),
            link: "-L/opt/pq/lib -lpq\n".to_string(),
        })
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// pkg-config is asked about `pq`, then `libpq`, and what it says is
    /// used. A library it doesn't know is linked by name alone.
    #[test]
    fn asks_pkg_config_by_name_then_with_lib_in_front() {
        let libraries = place(&names(&["pq", "m"]), &[], &[], false, knows_libpq);

        assert_eq!(libraries.compile, ["-I/opt/pq/include"]);
        assert_eq!(libraries.link, ["-L/opt/pq/lib", "-lpq", "-lm"]);
        assert_eq!(libraries.unplaced, ["m"]);
    }

    /// Folders the target names are used, and pkg-config isn't asked.
    #[test]
    fn uses_the_target_folders_instead_of_pkg_config() {
        let include = [PathBuf::from("/opt/sdl/include")];
        let lib = [PathBuf::from("/opt/my libs")];

        let libraries = place(&names(&["sdl2"]), &include, &lib, false, |_| {
            panic!("pkg-config was asked")
        });

        assert_eq!(libraries.compile, ["-I/opt/sdl/include"]);
        assert_eq!(
            libraries.link,
            [quoted("-L/opt/my libs"), "-lsdl2".to_string()]
        );
        assert!(libraries.unplaced.is_empty());
    }

    /// Options two libraries share are given once.
    #[test]
    fn gives_shared_options_once() {
        let describe = |name: &str| {
            Some(Described {
                compile: "-I/opt/homebrew/include".to_string(),
                link: format!("-L/opt/homebrew/lib -l{name}"),
            })
        };

        let libraries = place(&names(&["png", "z"]), &[], &[], false, describe);

        assert_eq!(libraries.compile, ["-I/opt/homebrew/include"]);
        assert_eq!(libraries.link, ["-L/opt/homebrew/lib", "-lpng", "-lz"]);
    }

    /// Header folders become system headers for GCC and Clang, whether the
    /// target named them or pkg-config did. z88dk only takes `-I`.
    #[test]
    fn gives_header_folders_as_system_headers_unless_told_not_to() {
        let include = [PathBuf::from("/opt/my headers")];
        let named = place(&names(&["sdl2"]), &include, &[], true, |_| None);
        let described = place(&names(&["pq"]), &[], &[], true, knows_libpq);
        let z88dk = place(&names(&["pq"]), &[], &[], false, knows_libpq);

        assert_eq!(
            named.compile,
            [format!("-isystem {}", quoted("/opt/my headers"))]
        );
        assert_eq!(described.compile, ["-isystem /opt/pq/include"]);
        assert_eq!(z88dk.compile, ["-I/opt/pq/include"]);
    }

    /// A failed build names the libraries linked by name alone, and the
    /// settings that say where they are.
    #[test]
    fn notes_the_libraries_it_did_not_find() {
        let one = place(&names(&["pq"]), &[], &[], false, |_| None);
        let two = place(&names(&["pq", "ssl", "z"]), &[], &[], false, |_| None);
        let none = place(&names(&["pq"]), &[], &[], false, knows_libpq);

        assert_eq!(
            one.note("desktop"),
            "\nCroft didn't find where the C library `pq` is installed, so the linker looked in its usual folders. If it's somewhere else, set `include_folders` and `library_folders` on target `desktop` in croft.toml."
        );
        assert!(two
            .note("desktop")
            .contains("the C libraries `pq`, `ssl` and `z` are installed"));
        assert_eq!(none.note("desktop"), "");
    }
}
