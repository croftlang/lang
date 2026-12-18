//! `croft update [name]`: moves the packages fetched with git to the newest
//! version each repository tags that can stand in for the one used now, or
//! just the package `name`. A package the project lists itself is moved in
//! croft.toml. One it only reaches through other packages is moved in
//! croft.lock, whose versions count as the lowest ones the program takes.
//! Nothing moves to a version that isn't compatible: that's a change to
//! make in croft.toml by hand.

use std::fs;
use std::path::Path;

use croft_analysis::manifest::{Manifest, PackageSource};
use croft_analysis::MANIFEST_FILE;
use croft_syntax::SourceId;
use toml_edit::DocumentMut;

use crate::fetch::{
    compatible, fetch, tagged_versions, version_numbers, Fetching, Lock, LOCK_FILE,
};
use crate::project::Project;

/// Updates the packages named in `arguments`, or all of them, for the
/// project in the current folder.
pub fn update(arguments: &[String]) -> Result<(), String> {
    update_in(Path::new("."), arguments)
}

/// Updates the packages named in `names`, or all of them, for the project
/// in `folder`.
fn update_in(folder: &Path, names: &[String]) -> Result<(), String> {
    let manifest_path = folder.join(MANIFEST_FILE);
    let lock_path = folder.join(LOCK_FILE);

    let manifest_before = fs::read_to_string(&manifest_path).map_err(|_| {
        format!(
            "`{}` has no croft.toml, so there's nothing to update",
            folder.display()
        )
    })?;

    // Loading first fetches anything missing and brings croft.lock up to
    // date, so it lists every package the program uses.
    Project::load(folder)?;

    let lock_before = fs::read_to_string(&lock_path).ok();
    let lock = Lock::read(folder)?;

    for name in names {
        if lock.find(name).is_none() {
            return Err(format!("the program doesn't use a package called `{name}` from git, so there's nothing to update"));
        }
    }

    let manifest = Manifest::parse(&manifest_before, SourceId(0)).map_err(|error| error.message)?;
    let mut document: DocumentMut = manifest_before
        .parse()
        .map_err(|error| format!("croft.toml doesn't read: {error}"))?;

    let mut moved_lock = lock.clone();
    let mut moved: Vec<String> = Vec::new();
    let mut held_back: Vec<String> = Vec::new();

    for locked in &lock.packages {
        if !names.is_empty() && !names.contains(&locked.name) {
            continue;
        }

        // A package the project lists counts from the version croft.toml
        // gives, which may be lower than the one another package needs.
        let listed =
            (manifest.dependencies.iter()).find_map(|dependency| match &dependency.source {
                PackageSource::Git { version, .. } if dependency.name.name == locked.name => {
                    Some(version.name.clone())
                }
                _ => None,
            });

        let versions = tagged_versions(&locked.git)?;

        let newest = (versions.iter())
            .filter(|version| compatible(version, &locked.version))
            .max_by_key(|version| version_numbers(version));

        if let Some(newer) = versions
            .last()
            .filter(|newer| !compatible(newer, &locked.version))
        {
            held_back.push(format!(
                "{} {newer} is out too, but it isn't compatible with {}. To move to it, change its version in croft.toml.",
                locked.name, locked.version
            ));
        }

        let Some(newest) = newest.cloned() else {
            continue;
        };

        let from = listed.clone().unwrap_or_else(|| locked.version.clone());

        if version_numbers(&newest) <= version_numbers(&from) {
            continue;
        }

        if listed.is_some() {
            document["dependencies"][&locked.name]["version"] = toml_edit::value(newest.as_str());
        }

        moved.push(format!("Updated {} {from} to {newest}", locked.name));

        if version_numbers(&newest) == version_numbers(&locked.version) {
            continue;
        }

        let (_, entry) = fetch(
            &locked.name,
            &locked.git,
            &newest,
            &Lock::default(),
            Fetching::Allowed,
        )?;

        moved_lock
            .packages
            .retain(|other| other.name != locked.name);
        moved_lock.packages.push(entry);
    }

    if !moved.is_empty() {
        write(&manifest_path, &document.to_string())?;
        moved_lock.write(folder, &lock)?;

        // Loading again takes the new versions, with whatever they use, and
        // locks them. If that fails, both files go back as they were.
        if let Err(error) = Project::load(folder) {
            write(&manifest_path, &manifest_before)?;

            match &lock_before {
                Some(text) => write(&lock_path, text)?,
                None => fs::remove_file(&lock_path).unwrap_or(()),
            }

            return Err(error);
        }
    }

    for line in moved.iter().chain(&held_back) {
        println!("{line}");
    }

    if moved.is_empty() {
        println!("Every package is at the newest compatible version.");
    }

    Ok(())
}

/// Writes `text` to the file at `path`.
fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("can't write `{}`: {error}", path.display()))
}
