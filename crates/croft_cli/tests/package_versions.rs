//! Packages that use packages, and which version of each a program gets:
//! the highest of the lowest versions asked for, as Go chooses, kept until
//! `croft update` moves it. The repositories are folders the test makes,
//! fetched with `file://` addresses, which `CROFT_ALLOW_FILE_PACKAGES`
//! allows for tests only. Skipped where there's no git or C compiler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Whether git and a C compiler are installed.
fn has_tools() -> bool {
    let works = |tool: &str| {
        Command::new(tool)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    };

    works("git") && works("cc")
}

/// Runs git in `repository`, which must succeed.
fn git(repository: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .output()
        .expect("git runs");

    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The `file://` address of the folder at `path`.
fn address(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// Writes `files` into the repository, commits them and tags the commit.
fn release(repository: &Path, files: &[(&str, String)], tag: &str) {
    fs::create_dir_all(repository).unwrap();

    if !repository.join(".git").exists() {
        git(repository, &["init", "--quiet"]);
    }

    for (file, text) in files {
        fs::write(repository.join(file), text).unwrap();
    }

    git(repository, &["add", "-A"]);
    git(
        repository,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            tag,
        ],
    );
    git(repository, &["tag", tag]);
}

/// Releases `version` of `money`, whose rate is `rate`.
fn release_money(root: &Path, version: &str, rate: i64) {
    let files = [
        (
            "croft.toml",
            format!("[package]\nname = \"money\"\nversion = \"{version}\"\n"),
        ),
        (
            "pricing.croft",
            format!("context Pricing {{\n  export {{ price }}\n\n  fn price(count: Int): Int = count * {rate}\n}}\n"),
        ),
    ];

    release(&root.join("money"), &files, &format!("v{version}"));
}

/// Releases `version` of `tax`, which uses `money` at `money_version`.
fn release_tax(root: &Path, version: &str, money_version: &str) {
    let money = address(&root.join("money"));

    let files = [
        (
            "croft.toml",
            format!("[package]\nname = \"tax\"\nversion = \"{version}\"\n\n[dependencies]\nmoney = {{ git = \"{money}\", version = \"{money_version}\" }}\n"),
        ),
        (
            "duty.croft",
            "context Duty {\n  export { duty }\n\n  import { price } from Money.Pricing\n\n  fn duty(count: Int): Int = price(count) + 1\n}\n".to_string(),
        ),
    ];

    release(&root.join("tax"), &files, &format!("v{version}"));
}

/// A shop that prints what three things cost with duty, and without when
/// it lists `money` itself.
fn write_shop(root: &Path, dependencies: &[(&str, &str)]) -> PathBuf {
    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();

    let listed: String = (dependencies.iter())
        .map(|(name, version)| {
            let at = address(&root.join(name));
            format!("{name} = {{ git = \"{at}\", version = \"{version}\" }}\n")
        })
        .collect();

    fs::write(
        shop.join("croft.toml"),
        format!("[package]\nname = \"shop\"\n\n[dependencies]\n{listed}\n[target.desktop]\n"),
    )
    .unwrap();

    let uses_money = dependencies.iter().any(|(name, _)| *name == "money");

    let (import, print, uses) = match uses_money {
        true => (
            "  import { price } from Money.Pricing\n",
            "      Console.print(\"{price(3)}\")\n",
            "\n    Till uses Money.Pricing",
        ),
        false => ("", "", ""),
    };

    let text = format!(
        "context Till {{
  export {{ Checkout }}

  import {{ duty }} from Tax.Duty
{import}
  service Checkout {{
    export {{ run }}

    fn run() {{
      calls {{ Console }}
    }} = {{
{print}      Console.print(\"{{duty(3)}}\")
    }}
  }}
}}

domain Shop {{
  contexts {{
    Till uses Tax.Duty{uses}
  }}

  import {{ Checkout }} from Till
}} = {{
  Checkout.run()
}}
"
    );

    fs::write(shop.join("shop.croft"), text).unwrap();

    shop
}

/// Runs `croft` in `folder` with `arguments`, its package cache in `root`.
fn croft(root: &Path, folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(arguments)
        .current_dir(folder)
        .env("CROFT_PACKAGES", root.join("cache"))
        .env("CROFT_ALLOW_FILE_PACKAGES", "1")
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// What a command printed: standard output, then standard error.
fn printed(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// What `croft run` printed, which must succeed.
fn ran(root: &Path, shop: &Path) -> String {
    let output = croft(root, shop, &["run", "."]);
    let (out, errors) = printed(&output);

    assert!(output.status.success(), "{errors}");

    out
}

/// A fresh folder for one test.
fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "croft_cli_package_versions_{name}_{}",
        std::process::id()
    ));
    fs::remove_dir_all(&root).ok();
    fs::create_dir_all(&root).unwrap();

    root
}

/// The shop asks for money 0.1.0 and tax asks for 0.1.1, so both get
/// 0.1.1, though 0.1.2 is out. `croft update` then moves money to 0.1.2 in
/// croft.toml and says 0.2.0 isn't compatible.
#[test]
fn takes_the_highest_version_asked_for_until_updated() {
    if !has_tools() {
        return;
    }

    let root = workspace("highest");

    release_money(&root, "0.1.0", 5);
    release_money(&root, "0.1.1", 6);
    release_tax(&root, "0.1.0", "0.1.1");
    release_money(&root, "0.1.2", 7);

    let shop = write_shop(&root, &[("money", "0.1.0"), ("tax", "0.1.0")]);

    assert_eq!(ran(&root, &shop), "18\n19\n");

    let lock = fs::read_to_string(shop.join("croft.lock")).unwrap();
    assert!(lock.contains("name = \"money\"\ngit = "), "{lock}");
    assert!(lock.contains("version = \"0.1.1\""), "{lock}");

    release_money(&root, "0.2.0", 9);

    let updated = croft(&root, &shop, &["update"]);
    let (out, errors) = printed(&updated);

    assert!(updated.status.success(), "{errors}");
    assert_eq!(
        out,
        "Updated money 0.1.0 to 0.1.2\nmoney 0.2.0 is out too, but it isn't compatible with 0.1.2. To move to it, change its version in croft.toml.\n"
    );

    let manifest = fs::read_to_string(shop.join("croft.toml")).unwrap();
    assert!(
        manifest.contains("version = \"0.1.2\" }\ntax"),
        "{manifest}"
    );

    assert_eq!(ran(&root, &shop), "21\n22\n");

    fs::remove_dir_all(root).ok();
}

/// A package the shop only reaches through tax is moved in croft.lock,
/// and the shop can't import it, since its croft.toml doesn't list it.
#[test]
fn updates_a_package_reached_through_another_in_the_lock() {
    if !has_tools() {
        return;
    }

    let root = workspace("reached");

    release_money(&root, "0.1.0", 5);
    release_tax(&root, "0.1.0", "0.1.0");

    let shop = write_shop(&root, &[("tax", "0.1.0")]);
    assert_eq!(ran(&root, &shop), "16\n");

    release_money(&root, "0.1.1", 6);

    let updated = croft(&root, &shop, &["update", "money"]);
    let (out, errors) = printed(&updated);

    assert!(updated.status.success(), "{errors}");
    assert_eq!(
        out,
        "Updated money 0.1.0 to 0.1.1\n",
        "{}",
        fs::read_to_string(shop.join("croft.lock")).unwrap()
    );
    assert!(!fs::read_to_string(shop.join("croft.toml"))
        .unwrap()
        .contains("money"));
    assert!(fs::read_to_string(shop.join("croft.lock"))
        .unwrap()
        .contains("version = \"0.1.1\""));

    assert_eq!(ran(&root, &shop), "19\n");

    let unchanged = croft(&root, &shop, &["update"]);
    assert_eq!(
        printed(&unchanged).0,
        "Every package is at the newest compatible version.\n"
    );

    // Importing money without listing it is refused.
    let text = fs::read_to_string(shop.join("shop.croft")).unwrap();
    let text = text.replace(
        "  import { duty } from Tax.Duty\n",
        "  import { duty } from Tax.Duty\n  import { price } from Money.Pricing\n",
    );
    fs::write(shop.join("shop.croft"), text).unwrap();

    let checked = croft(&root, &shop, &["check", "."]);
    let (_, errors) = printed(&checked);

    assert!(!checked.status.success());
    let message = "`Money.Pricing` is in a package that this project's croft.toml doesn't list in [dependencies]. Add it there to use it";

    // Reported once, though the import's `from` is also a name with dots.
    assert_eq!(errors.matches(message).count(), 1, "{errors}");

    fs::remove_dir_all(root).ok();
}

/// Versions that can't stand in for each other can't both be used.
#[test]
fn refuses_versions_that_arent_compatible() {
    if !has_tools() {
        return;
    }

    let root = workspace("incompatible");

    release_money(&root, "0.1.0", 5);
    release_money(&root, "0.2.0", 6);
    release_tax(&root, "0.1.0", "0.2.0");

    let shop = write_shop(&root, &[("money", "0.1.0"), ("tax", "0.1.0")]);

    let checked = croft(&root, &shop, &["check", "."]);
    let (_, errors) = printed(&checked);

    assert!(!checked.status.success());
    assert!(
        errors.contains(
            "`shop` needs money 0.1.0 but `tax` needs 0.2.0: these versions aren't compatible"
        ),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}

/// A package the project uses by `path` stands in for any copy of it that
/// another package fetches with git, so both can be worked on at once.
/// It isn't locked. A package fetched with git can't use one by `path`.
#[test]
fn uses_the_projects_own_folder_for_a_package() {
    if !has_tools() {
        return;
    }

    let root = workspace("folder");

    release_money(&root, "0.1.0", 5);
    release_tax(&root, "0.1.0", "0.1.0");

    let shop = write_shop(&root, &[("tax", "0.1.0")]);

    let local = root.join("money-here");
    fs::create_dir_all(&local).unwrap();
    fs::write(
        local.join("croft.toml"),
        "[package]\nname = \"money\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        local.join("pricing.croft"),
        "context Pricing {\n  export { price }\n\n  fn price(count: Int): Int = count * 100\n}\n",
    )
    .unwrap();

    let manifest = fs::read_to_string(shop.join("croft.toml")).unwrap();
    let manifest = manifest.replace(
        "[dependencies]\n",
        "[dependencies]\nmoney = { path = \"../money-here\" }\n",
    );
    fs::write(shop.join("croft.toml"), manifest).unwrap();

    assert_eq!(ran(&root, &shop), "301\n");

    let lock = fs::read_to_string(shop.join("croft.lock")).unwrap();
    assert!(!lock.contains("money"), "{lock}");

    // A package from git that names a folder of its own is refused.
    let tax = root.join("tax");
    let files = [(
        "croft.toml",
        "[package]\nname = \"tax\"\nversion = \"0.1.1\"\n\n[dependencies]\nmoney = { path = \"../money\" }\n".to_string(),
    )];
    release(&tax, &files, "v0.1.1");

    let shop = write_shop(&root, &[("tax", "0.1.1")]);
    let checked = croft(&root, &shop, &["check", "."]);
    let (_, errors) = printed(&checked);

    assert!(!checked.status.success());
    assert!(
        errors.contains("package `tax` uses `money` from a folder, which only its own machine has: it needs a `git` address and `version` for it"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}

/// `croft add` says whether the package, or any package it uses, has
/// native C.
#[test]
fn says_when_a_package_it_uses_has_native_c() {
    if !has_tools() {
        return;
    }

    let root = workspace("native");

    let money = root.join("money");
    let files = [
        (
            "croft.toml",
            "[package]\nname = \"money\"\nversion = \"0.1.0\"\n\n[adapter.CRates]\nnative = [\"rates.c\"]\nlibraries = [\"m\"]\n".to_string(),
        ),
        (
            "pricing.croft",
            "context Pricing {\n  export { price }\n\n  fn price(count: Int): Int = count * 5\n}\n".to_string(),
        ),
        ("rates.c", "int money_rate(void) { return 5; }\n".to_string()),
    ];
    release(&money, &files, "v0.1.0");
    release_tax(&root, "0.1.0", "0.1.0");

    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    fs::write(shop.join("croft.toml"), "[package]\nname = \"shop\"\n").unwrap();
    fs::write(
        shop.join("till.croft"),
        "context Till {\n  fn one(): Int = 1\n}\n",
    )
    .unwrap();

    let added = croft(&root, &shop, &["add", &address(&root.join("tax"))]);
    let (out, errors) = printed(&added);

    assert!(added.status.success(), "{errors}");
    assert!(
        out.ends_with("money has native C for these adapters: `CRates`, linking m. Native C can do anything the program can, so read it before you bind one.\n"),
        "{out}"
    );

    fs::remove_dir_all(root).ok();
}
