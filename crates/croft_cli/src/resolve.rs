//! Which packages a program uses, and which version of each: the
//! project's `[dependencies]`, then each package's own, followed until
//! nothing new turns up.
//!
//! A program has one version of each package. The version written in
//! `[dependencies]` is the lowest that will do, and Croft takes the highest
//! of the lowest versions asked for, as Go does. So if the program asks for
//! `money` 1.2.0 and `postgres` asks for 1.4.0, both get 1.4.0, even when
//! 1.9.0 exists, and a new release never changes a build until someone runs
//! `croft update`. The versions in `croft.lock` count as lowest versions
//! too, which is how `croft update` moves a package the program doesn't
//! list itself. A package used by `path` in the project's own croft.toml
//! replaces any other package of that name, for working on two at once.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::manifest::{package_prefix, Manifest, PackageSource};
use croft_analysis::MANIFEST_FILE;
use croft_syntax::SourceId;

use crate::fetch::{compatible, fetch, manifest_at, version_numbers, Fetching, Lock};

/// A package the program uses.
pub struct Package {
    /// Its name, such as `money`.
    pub name: String,
    /// The folder that holds it: its `path`, or where it was fetched to in
    /// the cache.
    pub folder: PathBuf,
    /// The name its contexts are imported by, such as `Money`.
    pub prefix: String,
    /// The prefixes of the packages it lists in its own `[dependencies]`,
    /// the only ones its contexts may use.
    pub uses: Vec<String>,
}

/// The packages a program uses, and the prefixes of those its own
/// croft.toml lists, which are the only ones its contexts may use.
pub struct Packages {
    pub packages: Vec<Package>,
    pub uses: Vec<String>,
}

/// Where a package is asked for from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Wanted {
    Path(PathBuf),
    Git { address: String, version: String },
}

/// One package asked for, and who asked: the program, a package, or
/// `croft.lock`.
#[derive(Debug, Clone)]
struct Asked {
    name: String,
    wanted: Wanted,
    by: String,
    /// The croft.toml that asks, for messages: `croft.toml` for the
    /// program's own, or the croft.toml of a package.
    manifest: String,
    /// The `path` or address as written, for messages.
    written: String,
}

/// The packages the program whose croft.toml is `manifest`, in `folder`,
/// uses, fetched where they need to be when `fetching` allows it, and
/// `croft.lock` written to match.
pub fn resolve(folder: &Path, manifest: &Manifest, fetching: Fetching) -> Result<Packages, String> {
    let lock = Lock::read(folder)?;
    let program = manifest.name.name.clone();

    let own_paths: BTreeMap<String, PathBuf> = (manifest.dependencies.iter())
        .filter_map(|dependency| match &dependency.source {
            PackageSource::Path(path) => {
                Some((dependency.name.name.clone(), folder.join(&path.name)))
            }
            PackageSource::Git { .. } => None,
        })
        .collect();

    let mut waiting: Vec<Asked> = asked_by(manifest, folder, &program, "croft.toml")?;
    let mut asked: Vec<Asked> = Vec::new();
    let mut seen: BTreeSet<(String, Wanted)> = BTreeSet::new();
    let mut manifests: BTreeMap<(String, Wanted), Manifest> = BTreeMap::new();

    loop {
        while let Some(mut ask) = waiting.pop() {
            if let Some(path) = own_paths.get(&ask.name) {
                ask.wanted = Wanted::Path(path.clone());
            }

            asked.push(ask.clone());

            if !seen.insert((ask.name.clone(), ask.wanted.clone())) {
                continue;
            }

            let package = read_manifest(&ask, &lock, fetching)?;
            let package_folder = match &ask.wanted {
                Wanted::Path(path) => Some(path.clone()),
                Wanted::Git { .. } => None,
            };

            for more in asked_by_package(&package, package_folder.as_deref(), &ask.name)? {
                waiting.push(more);
            }

            manifests.insert((ask.name.clone(), ask.wanted.clone()), package);
        }

        // A version croft.lock holds counts as a lowest version too, when
        // it can stand in for what the rest ask for.
        for locked in &lock.packages {
            let highest = highest_git(&asked, &locked.name);

            let Some((address, version)) = highest else {
                continue;
            };

            let counts = address == locked.git
                && compatible(&version, &locked.version)
                && version_numbers(&locked.version) > version_numbers(&version);

            if counts {
                waiting.push(Asked {
                    name: locked.name.clone(),
                    wanted: Wanted::Git {
                        address: locked.git.clone(),
                        version: locked.version.clone(),
                    },
                    by: "croft.lock".to_string(),
                    manifest: "croft.lock".to_string(),
                    written: locked.git.clone(),
                });
            }
        }

        if waiting.is_empty() {
            break;
        }
    }

    let chosen = choose(&asked)?;

    // Only the packages the program reaches through the chosen versions
    // are used.
    let mut packages: Vec<Package> = Vec::new();
    let mut locked = Lock::default();
    let mut reached: Vec<String> = manifest
        .dependencies
        .iter()
        .map(|d| d.name.name.clone())
        .collect();
    let mut done: BTreeSet<String> = BTreeSet::new();

    while let Some(name) = reached.pop() {
        if !done.insert(name.clone()) {
            continue;
        }

        let wanted = &chosen[&name];
        let package = &manifests[&(name.clone(), wanted.clone())];

        let package_folder = match wanted {
            Wanted::Path(path) => path.clone(),
            Wanted::Git { address, version } => {
                let (fetched, entry) = fetch(&name, address, version, &lock, fetching)?;
                locked.packages.push(entry);
                fetched
            }
        };

        reached.extend(package.dependencies.iter().map(|d| d.name.name.clone()));

        // `read_dependency` has already checked each name makes a prefix.
        let prefix = package_prefix(&name).unwrap_or_default();

        if let Some(other) = packages.iter().find(|p| p.prefix == prefix) {
            return Err(format!(
                "packages `{}` and `{name}` are both imported as `{prefix}`, so a program can only use one of them",
                other.name
            ));
        }

        packages.push(Package {
            name: name.clone(),
            folder: package_folder,
            prefix,
            uses: prefixes(package),
        });
    }

    if fetching == Fetching::Allowed {
        locked.write(folder, &lock)?;
    }

    packages.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(Packages {
        packages,
        uses: prefixes(manifest),
    })
}

/// The prefixes of the packages `manifest` lists.
fn prefixes(manifest: &Manifest) -> Vec<String> {
    (manifest.dependencies.iter())
        .filter_map(|dependency| package_prefix(&dependency.name.name))
        .collect()
}

/// The packages a croft.toml asks for, with `path`s read from `folder`.
fn asked_by(
    manifest: &Manifest,
    folder: &Path,
    by: &str,
    described: &str,
) -> Result<Vec<Asked>, String> {
    let asked = (manifest.dependencies.iter()).map(|dependency| {
        let (wanted, written) = match &dependency.source {
            PackageSource::Path(path) => (Wanted::Path(folder.join(&path.name)), path.name.clone()),
            PackageSource::Git { address, version } => (
                Wanted::Git {
                    address: address.name.clone(),
                    version: version.name.clone(),
                },
                address.name.clone(),
            ),
        };

        Asked {
            name: dependency.name.name.clone(),
            wanted,
            by: by.to_string(),
            manifest: described.to_string(),
            written,
        }
    });

    Ok(asked.collect())
}

/// The packages a package asks for. One that came from a folder may name
/// others by `path`, from its own folder; one fetched with git can't,
/// since no other machine has the folder.
fn asked_by_package(
    manifest: &Manifest,
    folder: Option<&Path>,
    name: &str,
) -> Result<Vec<Asked>, String> {
    let described = format!("the croft.toml of package `{name}`");

    let Some(folder) = folder else {
        let by_path = (manifest.dependencies.iter())
            .find(|dependency| matches!(dependency.source, PackageSource::Path(_)));

        if let Some(dependency) = by_path {
            return Err(format!(
                "package `{name}` uses `{}` from a folder, which only its own machine has: it needs a `git` address and `version` for it",
                dependency.name.name
            ));
        }

        return asked_by(manifest, Path::new(""), name, &described);
    };

    asked_by(manifest, folder, name, &described)
}

/// The croft.toml of the package asked for, checked to name it, and for a
/// version fetched with git, to say that version.
fn read_manifest(ask: &Asked, lock: &Lock, fetching: Fetching) -> Result<Manifest, String> {
    let name = &ask.name;

    let text = match &ask.wanted {
        Wanted::Path(path) => {
            let written = &ask.written;

            if !path.is_dir() {
                return Err(capitalised(format!(
                    "{} says package `{name}` is in `{written}`, but there's no folder there",
                    ask.manifest
                )));
            }

            fs::read_to_string(path.join(MANIFEST_FILE)).map_err(|_| {
                format!("`{written}` has no croft.toml, so it isn't a package: package `{name}` needs one that names it")
            })?
        }
        Wanted::Git { address, version } => manifest_at(name, address, version, lock, fetching)?,
    };

    let manifest = Manifest::parse(&text, SourceId(0)).map_err(|error| {
        format!(
            "can't read the croft.toml of package `{name}`: {}",
            error.message
        )
    })?;

    if let Some(table) = manifest.adapters.first() {
        return Err(old_adapter_table(name, &table.name.name));
    }

    let called = &manifest.name.name;

    if called != name {
        return Err(match ask.manifest.as_str() {
            "croft.toml" => format!("`{name}` is called `{called}` in its croft.toml: use that name in [dependencies]"),
            other => format!("`{name}` is called `{called}` in its croft.toml: use that name in the [dependencies] of {other}"),
        });
    }

    if let Wanted::Git { version, .. } = &ask.wanted {
        if manifest.version.as_ref() != Some(version) {
            let holds = manifest.version.as_deref().unwrap_or("no version");

            return Err(format!(
                "the tag `v{version}` of package `{name}` has {holds} in its croft.toml, so Croft won't use it as {version}"
            ));
        }
    }

    Ok(manifest)
}

/// The address and highest version anyone asks for of the package `name`
/// with git, if anyone does.
fn highest_git(asked: &[Asked], name: &str) -> Option<(String, String)> {
    (asked.iter())
        .filter(|ask| ask.name == name)
        .filter_map(|ask| match &ask.wanted {
            Wanted::Git { address, version } => Some((address.clone(), version.clone())),
            Wanted::Path(_) => None,
        })
        .max_by_key(|(_, version)| version_numbers(version))
}

/// The one package of each name the program uses. Every version asked for
/// must be able to stand in for the highest, and every ask must be for the
/// same package: the same address, or the same folder.
fn choose(asked: &[Asked]) -> Result<BTreeMap<String, Wanted>, String> {
    let mut by_name: BTreeMap<&str, Vec<&Asked>> = BTreeMap::new();

    for ask in asked {
        by_name.entry(&ask.name).or_default().push(ask);
    }

    let mut chosen = BTreeMap::new();

    for (name, asks) in by_name {
        let first = asks[0];

        if let Some(other) = asks
            .iter()
            .find(|ask| !same_package(&ask.wanted, &first.wanted))
        {
            return Err(format!(
                "two different packages are called `{name}`: `{}` uses one from {} and `{}` one from {}, and a program can only use one",
                first.by,
                place(&first.wanted),
                other.by,
                place(&other.wanted)
            ));
        }

        let highest = (asks.iter())
            .max_by_key(|ask| match &ask.wanted {
                Wanted::Git { version, .. } => version_numbers(version),
                Wanted::Path(_) => None,
            })
            .expect("asked at least once");

        if let Wanted::Git { version: top, .. } = &highest.wanted {
            for ask in &asks {
                let Wanted::Git { version, .. } = &ask.wanted else {
                    continue;
                };

                if !compatible(version, top) {
                    return Err(format!(
                        "`{}` needs {name} {version} but `{}` needs {top}: these versions aren't compatible",
                        ask.by, highest.by
                    ));
                }
            }
        }

        chosen.insert(name.to_string(), highest.wanted.clone());
    }

    Ok(chosen)
}

/// Whether two asks are for the same package: the same git address, or
/// the same folder.
fn same_package(a: &Wanted, b: &Wanted) -> bool {
    match (a, b) {
        (Wanted::Git { address: a, .. }, Wanted::Git { address: b, .. }) => a == b,
        (Wanted::Path(a), Wanted::Path(b)) => {
            let a = fs::canonicalize(a).unwrap_or_else(|_| a.clone());
            let b = fs::canonicalize(b).unwrap_or_else(|_| b.clone());

            a == b
        }
        _ => false,
    }
}

/// Where a package is asked for from, for messages.
fn place(wanted: &Wanted) -> String {
    match wanted {
        Wanted::Path(path) => format!("`{}`", path.display()),
        Wanted::Git { address, .. } => format!("`{address}`"),
    }
}

/// `text`, a message, starting with "The" where it starts with "the".
/// A message starting with `croft.toml` keeps it as the file is called.
fn capitalised(text: String) -> String {
    match text.strip_prefix("the ") {
        Some(rest) => format!("The {rest}"),
        None => text,
    }
}

/// The error for a package whose croft.toml still names its C in an
/// `[adapter.<module>]` table, which Croft no longer reads.
fn old_adapter_table(name: &str, module: &str) -> String {
    format!(
        "package `{name}` names its C in `[adapter.{module}]` in its croft.toml, which Croft doesn't read any more: \
         an adapter names its own C now, as in `@adapter(<module>.<port>, native: [\"<file>.c\"])` in the package's source, \
         with paths read from the folder of the adapter's file. C for one machine goes on an adapter of its own, which the adapters table \
         of that machine's target takes. Use a version of `{name}` written that way"
    )
}
