//! Fetching packages with git, into a cache every project on the machine
//! shares, and `croft.lock`, which says which commit of each was used.
//!
//! Croft runs the `git` already on the machine, so private repositories work
//! with the logins people already have. Each repository is kept as a bare
//! clone in the cache, and each version used is written out from git's own
//! objects into a folder of its own. Writing the files from the objects
//! means every machine gets the same bytes, line endings included, and that
//! no filter, hook, submodule or link in the repository is ever followed.
//!
//! A package is fetched at the tag `v` and its version, `v0.1.0`. The first
//! time, its commit and a hash of its files go in `croft.lock`. After that
//! the cache is used without the network, and a package fetched again must
//! have the same commit and the same files, or it's refused.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The file beside `croft.toml` that holds what was fetched.
pub const LOCK_FILE: &str = "croft.lock";

/// The file in a fetched version's folder that holds the hash of its
/// files. It's written last, so a folder without one was never finished.
const FINISHED_FILE: &str = ".croft-fetched";

/// What `croft.lock` holds: one entry for each package fetched with git.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    #[serde(default, rename = "package")]
    pub packages: Vec<Locked>,
}

/// One package in `croft.lock`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Locked {
    pub name: String,
    pub git: String,
    pub version: String,
    /// The full id of the commit the tag pointed at.
    pub commit: String,
    /// `sha256:` and the hash of the package's files, as git stores them.
    pub hash: String,
}

/// Whether a command may use the network to fetch what isn't in the cache.
/// The language server never does: opening a project in an editor mustn't
/// run git against addresses a file in it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetching {
    Allowed,
    Never,
}

impl Lock {
    /// Reads `croft.lock` in `folder`, or an empty one when there's none.
    pub fn read(folder: &Path) -> Result<Lock, String> {
        let path = folder.join(LOCK_FILE);

        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(Lock::default());
        };

        toml::from_str(&text).map_err(|error| {
            format!(
                "can't read `{}`: {}. Croft writes it, so delete it and Croft will write it again",
                path.display(),
                error.message()
            )
        })
    }

    /// Writes `croft.lock` in `folder`, sorted by name, when it differs
    /// from what's there. With no packages there's no file.
    pub fn write(&self, folder: &Path, before: &Lock) -> Result<(), String> {
        if self == before {
            return Ok(());
        }

        let path = folder.join(LOCK_FILE);

        if self.packages.is_empty() {
            fs::remove_file(&path).ok();
            return Ok(());
        }

        let mut sorted = self.clone();
        sorted.packages.sort_by(|a, b| a.name.cmp(&b.name));

        let body = toml::to_string(&sorted).map_err(|error| error.to_string())?;
        let text = format!(
            "# Written by Croft: the commit and files of each package fetched with git.\n\n{body}"
        );

        fs::write(&path, text).map_err(|error| format!("can't write `{}`: {error}", path.display()))
    }

    /// The entry for the package `name`, if there is one.
    pub fn find(&self, name: &str) -> Option<&Locked> {
        self.packages.iter().find(|locked| locked.name == name)
    }
}

/// The folder holding the package `name` at `version`, fetched from
/// `address` into the cache when it isn't there already, and its entry for
/// `croft.lock`. With an entry in `lock`, the package must still have the
/// commit and files it had then.
pub fn fetch(
    name: &str,
    address: &str,
    version: &str,
    lock: &Lock,
    fetching: Fetching,
) -> Result<(PathBuf, Locked), String> {
    let cache = cache_folder()?;
    let locked = lock
        .find(name)
        .filter(|locked| locked.git == address && locked.version == version);

    // A version in the cache with the commit and files croft.lock gives
    // needs no network.
    if let Some(locked) = locked {
        let folder = version_folder(&cache, name, version, &locked.commit);

        if finished_hash(&folder).as_deref() == Some(locked.hash.as_str()) {
            return Ok((folder, locked.clone()));
        }
    }

    if fetching == Fetching::Never {
        return Err(not_fetched(name, version));
    }

    let repository = update_repository(&cache, address)?;
    let tag = format!("v{version}");
    let commit = tag_commit(&repository, &tag).ok_or_else(|| {
        format!("package `{name}` has no tag `{tag}` at `{address}`, so version {version} can't be fetched")
    })?;

    if let Some(locked) = locked.filter(|locked| locked.commit != commit) {
        return Err(moved_tag(name, &tag, &locked.commit, &commit));
    }

    let folder = version_folder(&cache, name, version, &commit);
    let hash = match finished_hash(&folder) {
        Some(hash) => hash,
        None => write_out(&repository, &commit, &folder)?,
    };

    if let Some(locked) = locked.filter(|locked| locked.hash != hash) {
        return Err(format!(
            "package `{name}` {version} doesn't match croft.lock: its files have changed since it was locked (croft.lock has {}, the files give {hash})",
            locked.hash
        ));
    }

    let entry = Locked {
        name: name.to_string(),
        git: address.to_string(),
        version: version.to_string(),
        commit,
        hash,
    };

    Ok((folder, entry))
}

/// The newest version tagged in the repository at `address`, with the
/// text of `croft.toml` at that tag, for `croft add`.
pub fn newest_version(address: &str) -> Result<(String, String), String> {
    let versions = tagged_versions(address)?;

    let Some(version) = versions.last() else {
        return Err(format!(
            "`{address}` has no version tags, such as `v0.1.0`, so there's nothing to add"
        ));
    };

    let repository = repository_folder(&cache_folder()?, address);

    let manifest =
        git(&repository, &["show", &format!("v{version}:croft.toml")]).map_err(|_| {
            format!("`{address}` has no croft.toml at `v{version}`, so it isn't a package")
        })?;

    Ok((version.clone(), manifest))
}

/// Every version the repository at `address` has a tag for, oldest first,
/// fetched from it now.
pub fn tagged_versions(address: &str) -> Result<Vec<String>, String> {
    let cache = cache_folder()?;
    let repository = update_repository(&cache, address)?;

    let tags = git(&repository, &["tag", "--list", "v*"])?;

    let mut versions: Vec<String> = (tags.lines())
        .filter_map(|tag| tag.strip_prefix('v'))
        .filter(|version| version_numbers(version).is_some())
        .map(str::to_string)
        .collect();

    versions.sort_by_key(|version| version_numbers(version));

    Ok(versions)
}

/// The text of the croft.toml of the package `name` at `version`, which
/// says what it uses. It's read from the cache when the cache has it, so a
/// version that isn't the one built still needs no network once seen. A
/// locked version is read at its locked commit, never at whatever the tag
/// points at in the cache now.
pub fn manifest_at(
    name: &str,
    address: &str,
    version: &str,
    lock: &Lock,
    fetching: Fetching,
) -> Result<String, String> {
    let cache = cache_folder()?;
    let repository = repository_folder(&cache, address);
    let tag = format!("v{version}");

    let locked =
        (lock.find(name)).filter(|locked| locked.git == address && locked.version == version);

    if let Some(locked) = locked {
        let folder = version_folder(&cache, name, version, &locked.commit);

        if finished_hash(&folder).is_some() {
            if let Ok(text) = fs::read_to_string(folder.join("croft.toml")) {
                return Ok(text);
            }
        }

        if has_commit(&repository, &locked.commit) {
            return show_manifest(&repository, name, address, &locked.commit, &tag);
        }

        if fetching == Fetching::Never {
            return Err(not_fetched(name, version));
        }

        let repository = update_repository(&cache, address)?;

        if has_commit(&repository, &locked.commit) {
            return show_manifest(&repository, name, address, &locked.commit, &tag);
        }

        let now = tag_commit(&repository, &tag).unwrap_or_default();

        return Err(moved_tag(name, &tag, &locked.commit, &now));
    }

    if repository.join("HEAD").is_file() && tag_commit(&repository, &tag).is_some() {
        return show_manifest(&repository, name, address, &tag, &tag);
    }

    if fetching == Fetching::Never {
        return Err(not_fetched(name, version));
    }

    let repository = update_repository(&cache, address)?;

    if tag_commit(&repository, &tag).is_none() {
        return Err(format!(
            "package `{name}` has no tag `{tag}` at `{address}`, so version {version} can't be fetched"
        ));
    }

    show_manifest(&repository, name, address, &tag, &tag)
}

/// The message for a package that isn't in the cache when Croft can't fetch.
fn not_fetched(name: &str, version: &str) -> String {
    format!("package `{name}` {version} hasn't been fetched yet: run `croft check` to fetch it")
}

/// The message for a tag that points somewhere else than croft.lock says.
fn moved_tag(name: &str, tag: &str, locked: &str, now: &str) -> String {
    format!(
        "the tag `{tag}` of package `{name}` has moved since croft.lock was written: it was at {} and is now at {}, so Croft won't use it. If you trust the new commit, take `{name}` out of croft.lock",
        short(locked),
        short(now)
    )
}

/// Whether the repository in the cache has the commit `commit`.
fn has_commit(repository: &Path, commit: &str) -> bool {
    repository.join("HEAD").is_file()
        && git(
            repository,
            &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        )
        .is_ok()
}

/// The croft.toml at `at`, a tag or a commit, in the repository. `tag` is
/// the version's tag, for the message.
fn show_manifest(
    repository: &Path,
    name: &str,
    address: &str,
    at: &str,
    tag: &str,
) -> Result<String, String> {
    git(repository, &["show", &format!("{at}:croft.toml")]).map_err(|_| {
        format!(
            "package `{name}` has no croft.toml at `{tag}` in `{address}`, so it isn't a package"
        )
    })
}

/// A version's three numbers, or `None` when it isn't three whole numbers.
pub fn version_numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(str::parse::<u64>);

    let numbers = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );

    parts.next().is_none().then_some(numbers)
}

/// Whether one version can stand in for another: the same first number,
/// and before 1.0.0 the same second number too, as in semantic versioning.
pub fn compatible(a: &str, b: &str) -> bool {
    let (Some(a), Some(b)) = (version_numbers(a), version_numbers(b)) else {
        return false;
    };

    a.0 == b.0 && (a.0 != 0 || a.1 == b.1)
}

/// The cache shared by every project on the machine: `CROFT_PACKAGES`, or
/// `.croft/packages` in the home folder.
fn cache_folder() -> Result<PathBuf, String> {
    if let Some(folder) = env::var_os("CROFT_PACKAGES") {
        return Ok(PathBuf::from(folder));
    }

    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .ok_or(
            "can't find the home folder to keep packages in: set `CROFT_PACKAGES` to a folder",
        )?;

    Ok(PathBuf::from(home).join(".croft").join("packages"))
}

/// The folder a fetched version is written to.
fn version_folder(cache: &Path, name: &str, version: &str, commit: &str) -> PathBuf {
    cache
        .join("src")
        .join(format!("{name}-{version}-{}", short(commit)))
}

/// The first 12 characters of a commit id, as people write them.
fn short(commit: &str) -> &str {
    &commit[..commit.len().min(12)]
}

/// The hash a finished version folder was written with, if it was finished.
fn finished_hash(folder: &Path) -> Option<String> {
    let text = fs::read_to_string(folder.join(FINISHED_FILE)).ok()?;

    Some(text.trim().to_string())
}

/// The bare clone of `address` in the cache, made or brought up to date
/// with every tag, moved ones included, so a moved tag can be seen.
fn update_repository(cache: &Path, address: &str) -> Result<PathBuf, String> {
    let repository = repository_folder(cache, address);

    if !repository.join("HEAD").is_file() {
        fs::create_dir_all(cache.join("git"))
            .map_err(|error| format!("can't create `{}`: {error}", cache.display()))?;

        let folder = repository.to_string_lossy().into_owned();
        git_in(
            cache,
            &["clone", "--bare", "--quiet", "--", address, &folder],
        )
        .map_err(|error| format!("can't fetch `{address}`: {error}"))?;
    }

    git(
        &repository,
        &[
            "fetch",
            "--quiet",
            "--force",
            "--",
            address,
            "+refs/tags/*:refs/tags/*",
        ],
    )
    .map_err(|error| format!("can't fetch `{address}`: {error}"))?;

    Ok(repository)
}

/// Where the bare clone of `address` is kept in the cache.
fn repository_folder(cache: &Path, address: &str) -> PathBuf {
    cache
        .join("git")
        .join(&hex(&Sha256::digest(address.as_bytes()))[..16])
}

/// The commit `tag` points at, if the repository has it.
fn tag_commit(repository: &Path, tag: &str) -> Option<String> {
    let commit = git(
        repository,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/tags/{tag}^{{commit}}"),
        ],
    )
    .ok()?;

    Some(commit.trim().to_string())
}

/// Writes the files of `commit` into `folder` from git's objects, and
/// gives back their hash. Only plain and executable files are written:
/// links, which could point outside the folder, and submodules are left
/// out. The hash covers each file's path, mode and bytes, in path order,
/// so it's the same on every machine and from any copy of the repository.
fn write_out(repository: &Path, commit: &str, folder: &Path) -> Result<String, String> {
    let listing = git(repository, &["ls-tree", "-r", "-z", "--full-tree", commit])?;

    let mut files: BTreeMap<String, (String, String)> = BTreeMap::new();

    for entry in listing.split('\0').filter(|entry| !entry.is_empty()) {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };

        let fields: Vec<&str> = meta.split(' ').collect();

        if let [mode @ ("100644" | "100755"), "blob", object] = fields[..] {
            files.insert(path.to_string(), (mode.to_string(), object.to_string()));
        }
    }

    if folder.exists() {
        fs::remove_dir_all(folder)
            .map_err(|error| format!("can't clear `{}`: {error}", folder.display()))?;
    }

    let mut hasher = Sha256::new();

    for (path, (mode, object)) in &files {
        if !is_safe_path(path) {
            return Err(format!(
                "the package has a file Croft won't write: `{path}`"
            ));
        }

        let bytes = git_bytes(repository, &["cat-file", "blob", object])?;

        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(mode.as_bytes());
        hasher.update([0]);
        hasher.update(bytes.len().to_string().as_bytes());
        hasher.update([0]);
        hasher.update(&bytes);

        let target = folder.join(path);

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("can't create `{}`: {error}", parent.display()))?;
        }

        fs::write(&target, &bytes)
            .map_err(|error| format!("can't write `{}`: {error}", target.display()))?;
    }

    let hash = format!("sha256:{}", hex(&hasher.finalize()));

    fs::write(folder.join(FINISHED_FILE), format!("{hash}\n"))
        .map_err(|error| format!("can't write `{}`: {error}", folder.display()))?;

    Ok(hash)
}

/// Whether a path from the repository stays inside the folder it's written
/// to: no `..`, no part that's empty or starts at the top of a drive.
fn is_safe_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();

    (parts.iter()).all(|part| {
        !part.is_empty() && *part != ".." && *part != "." && !part.contains(['\\', ':'])
    })
}

/// Runs git in `repository` and gives back what it printed.
fn git(repository: &Path, arguments: &[&str]) -> Result<String, String> {
    let bytes = git_bytes(repository, arguments)?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Runs git in `folder` and gives back what it printed, as text.
fn git_in(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = git_command(folder)
        .args(arguments)
        .output()
        .map_err(|error| format!("can't run git, which Croft fetches packages with: {error}"))?;

    match output.status.success() {
        true => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        false => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
    }
}

/// Runs git in the bare repository and gives back the bytes it printed.
fn git_bytes(repository: &Path, arguments: &[&str]) -> Result<Vec<u8>, String> {
    let output = git_command(repository)
        .arg("--git-dir=.")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("can't run git, which Croft fetches packages with: {error}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    Ok(output.stdout)
}

/// Git, run in `folder`, kept to `https` and `ssh` and never asking for a
/// password on the terminal, so a missing login fails instead of waiting.
/// `CROFT_ALLOW_FILE_PACKAGES` lets it use `file` too, for tests.
fn git_command(folder: &Path) -> Command {
    let protocols = match env::var_os("CROFT_ALLOW_FILE_PACKAGES") {
        Some(_) => "https:ssh:file",
        None => "https:ssh",
    };

    let mut command = Command::new("git");
    command
        .current_dir(folder)
        .env("GIT_ALLOW_PROTOCOL", protocols)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.hooksPath=/dev/null"]);

    command
}

/// Bytes as lowercase hex.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Tests for the parts that don't need git.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_paths_inside_the_folder() {
        assert!(is_safe_path("src/pricing.croft"));
        assert!(!is_safe_path("../escape.c"));
        assert!(!is_safe_path("a/../../b"));
        assert!(!is_safe_path("/etc/passwd"));
        assert!(!is_safe_path("c:/x"));
    }

    #[test]
    fn tells_compatible_versions() {
        assert!(compatible("1.2.0", "1.9.3"));
        assert!(!compatible("1.4.0", "2.0.0"));
        assert!(compatible("0.2.0", "0.2.5"));
        assert!(!compatible("0.1.0", "0.2.0"));
        assert_eq!(version_numbers("1.10.2"), Some((1, 10, 2)));
        assert_eq!(version_numbers("1.2"), None);
    }

    #[test]
    fn writes_hex() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
    }
}
