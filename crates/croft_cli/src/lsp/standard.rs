//! The standard library as files an editor can open.
//!
//! Its contexts are built into the compiler, so there is no file of theirs
//! in the project. Going to one of their declarations writes each of them
//! to a folder of their own, once, and opens it from there. The files are
//! read-only: changing them would change nothing.
//!
//! The folder is this user's alone: it sits in their cache folder, made so
//! only they can open it, and one that's someone else's or that others can
//! write in is never used. A shared folder such as `/tmp` would let another
//! user put a folder or link there first and choose what the editor opens.
//! With no cache folder to use, a new folder with a random name is made in
//! the temporary folder instead.

use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use croft_analysis::standard::standard_source_id;
use croft_syntax::SourceId;

/// The version of Croft whose standard contexts are written.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How many random names are tried for a temporary folder before giving up.
const TEMPORARY_TRIES: u32 = 8;

/// The name of the file a standard context is written to.
fn file_name(context: &str) -> String {
    format!("{context}.croft")
}

/// Writes the standard contexts, unless they already are, and gives back
/// the folder they're in, or `None` when they can't be written.
fn written() -> Option<&'static Path> {
    static WRITTEN: OnceLock<Option<PathBuf>> = OnceLock::new();

    let folder = WRITTEN.get_or_init(|| {
        let folder = cached().or_else(temporary)?;
        write_into(&folder)?;

        Some(folder)
    });

    folder.as_deref()
}

/// Writes each standard context into `folder`, leaving files that already
/// hold the right text alone.
fn write_into(folder: &Path) -> Option<()> {
    for standard in &croft_std::CONTEXTS {
        let text = standard.source;
        let path = folder.join(file_name(standard.name));

        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            continue;
        }

        // A read-only file from an earlier run is replaced, not written over.
        let _ = std::fs::remove_file(&path);

        std::fs::write(&path, text).ok()?;

        let mut permissions = std::fs::metadata(&path).ok()?.permissions();
        permissions.set_readonly(true);

        let _ = std::fs::set_permissions(&path, permissions);
    }

    Some(())
}

/// This version's folder in the user's cache folder, made if need be, or
/// `None` when there's no cache folder or it isn't safe to use.
fn cached() -> Option<PathBuf> {
    let cache = cache_folder(|name| std::env::var_os(name))?;
    std::fs::create_dir_all(&cache).ok()?;

    let croft = private_folder(&cache.join("croft"))?;

    private_folder(&croft.join(format!("standard-{VERSION}")))
}

/// The user's cache folder as the platform names it: `~/Library/Caches` on
/// macOS, `%LOCALAPPDATA%` on Windows, and `$XDG_CACHE_HOME` or `~/.cache`
/// elsewhere. `variable` reads an environment variable.
fn cache_folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| {
        let path = PathBuf::from(variable(name)?);

        path.is_absolute().then_some(path)
    };

    if cfg!(windows) {
        return absolute("LOCALAPPDATA");
    }

    if cfg!(target_os = "macos") {
        return Some(absolute("HOME")?.join("Library/Caches"));
    }

    if let Some(cache) = absolute("XDG_CACHE_HOME") {
        return Some(cache);
    }

    Some(absolute("HOME")?.join(".cache"))
}

/// Makes `path` a folder only this user can open, or checks the one already
/// there is safe: a real folder, not a link, that's this user's and that
/// nobody else can write in. Gives back `None` when it isn't.
#[cfg(unix)]
fn private_folder(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    let made = std::fs::DirBuilder::new().mode(0o700).create(path);

    if let Err(error) = made {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return None;
        }
    }

    let metadata = std::fs::symlink_metadata(path).ok()?;

    if !is_safe(metadata.is_dir(), metadata.uid(), metadata.mode(), user()) {
        return None;
    }

    Some(path.to_path_buf())
}

/// Makes `path` a folder. Windows keeps a user's own folders, the cache
/// folder included, to that user.
#[cfg(not(unix))]
fn private_folder(path: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(path).ok()?;

    Some(path.to_path_buf())
}

/// Whether a folder can be trusted with the standard files: it's a real
/// folder, `owner` is `user`, and neither its group nor others can write in it.
#[cfg(unix)]
fn is_safe(is_folder: bool, owner: u32, mode: u32, user: u32) -> bool {
    is_folder && owner == user && mode & 0o022 == 0
}

/// The id of the user running the language server.
#[cfg(unix)]
fn user() -> u32 {
    extern "C" {
        fn getuid() -> u32;
    }

    // SAFETY: `getuid` takes nothing, always succeeds and touches no memory.
    unsafe { getuid() }
}

/// Makes a new folder with a random name in the temporary folder, only this
/// user can open, or gives back `None` when none can be made.
fn temporary() -> Option<PathBuf> {
    let base = std::env::temp_dir();

    for _ in 0..TEMPORARY_TRIES {
        let path = base.join(format!("croft-{VERSION}-standard-{:016x}", random()));

        // Making the folder fails when anything is already there, a link
        // included, so a folder made here is always a new one of ours.
        if new_folder(&path).is_ok() {
            return Some(path);
        }
    }

    None
}

/// Makes a folder that mustn't already exist, only this user can open.
#[cfg(unix)]
fn new_folder(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    std::fs::DirBuilder::new().mode(0o700).create(path)
}

/// Makes a folder that mustn't already exist. Windows keeps the temporary
/// folder, and so the folders in it, to the user.
#[cfg(not(unix))]
fn new_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

/// A number no one can guess ahead of time, from the standard library's
/// randomly keyed hasher, the process id and the time.
fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());

    if let Ok(time) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        hasher.write_u128(time.as_nanos());
    }

    hasher.finish()
}

/// The file a standard source can be read from, written if need be.
pub fn path_of(id: SourceId) -> Option<PathBuf> {
    let context = croft_std::CONTEXTS
        .iter()
        .find(|context| standard_source_id(context.name) == id)?;

    Some(written()?.join(file_name(context.name)))
}

/// The standard source a path is one of, and its text.
pub fn source_at(path: &Path) -> Option<(SourceId, &'static str)> {
    let name = path.file_name()?.to_str()?;

    let context = croft_std::CONTEXTS
        .iter()
        .find(|context| file_name(context.name) == name)?;

    // Only a file named like a standard one gets this far, so the standard
    // files aren't written for every file the editor changes.
    if path.parent()? != written()? {
        return None;
    }

    Some((standard_source_id(context.name), context.source))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder for one test, empty to start with.
    #[cfg(unix)]
    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("croft-standard-test-{}-{name}", std::process::id()));

        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();

        path
    }

    /// Environment variables read from a list instead of the process.
    fn variables(list: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let list: Vec<(String, String)> = list
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();

        move |name| {
            list.iter()
                .find(|(n, _)| n == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_cache_folder_on_macos() {
        let found = cache_folder(variables(&[("HOME", "/Users/me")]));
        assert_eq!(found, Some(PathBuf::from("/Users/me/Library/Caches")));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_cache_folder_follows_xdg() {
        let set = variables(&[("HOME", "/home/me"), ("XDG_CACHE_HOME", "/cache/me")]);
        assert_eq!(cache_folder(set), Some(PathBuf::from("/cache/me")));

        let unset = variables(&[("HOME", "/home/me")]);
        assert_eq!(cache_folder(unset), Some(PathBuf::from("/home/me/.cache")));

        // A relative path isn't a cache folder, so `~/.cache` is used.
        let relative = variables(&[("HOME", "/home/me"), ("XDG_CACHE_HOME", "cache")]);
        assert_eq!(
            cache_folder(relative),
            Some(PathBuf::from("/home/me/.cache"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_cache_folder_on_windows() {
        let found = cache_folder(variables(&[("LOCALAPPDATA", r"C:\Users\me\AppData\Local")]));
        assert_eq!(found, Some(PathBuf::from(r"C:\Users\me\AppData\Local")));
    }

    #[test]
    fn no_home_means_no_cache_folder() {
        assert_eq!(cache_folder(variables(&[])), None);
        assert_eq!(cache_folder(variables(&[("HOME", "home")])), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_folder_is_only_the_users() {
        use std::os::unix::fs::PermissionsExt;

        let base = scratch("new");
        let folder = private_folder(&base.join("croft")).expect("made");
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();

        assert_eq!(mode & 0o777, 0o700);

        // The same folder is used again on the next run.
        assert_eq!(private_folder(&folder), Some(folder));

        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_the_folder_is_refused() {
        let base = scratch("link");
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();

        let planted = base.join("croft");
        std::os::unix::fs::symlink(&elsewhere, &planted).unwrap();

        assert_eq!(private_folder(&planted), None);

        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_others_can_write_in_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let base = scratch("open");
        let folder = base.join("croft");
        std::fs::create_dir(&folder).unwrap();

        let open = std::fs::Permissions::from_mode(0o777);
        std::fs::set_permissions(&folder, open).unwrap();

        assert_eq!(private_folder(&folder), None);

        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_of_someone_elses_is_refused() {
        let me = user();

        assert!(is_safe(true, me, 0o700, me));
        assert!(is_safe(true, me, 0o755, me));
        assert!(!is_safe(true, me + 1, 0o700, me));
        assert!(!is_safe(false, me, 0o700, me));
        assert!(!is_safe(true, me, 0o770, me));
    }

    #[test]
    fn a_temporary_folder_is_new_each_time() {
        let first = temporary().expect("made");
        let second = temporary().expect("made");

        assert_ne!(first, second);
        assert!(first.starts_with(std::env::temp_dir()));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mode = std::fs::metadata(&first).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }

        std::fs::remove_dir(first).unwrap();
        std::fs::remove_dir(second).unwrap();
    }
}
