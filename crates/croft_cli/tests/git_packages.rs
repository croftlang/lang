//! Packages fetched with git: `croft add` adds the newest tagged version
//! and locks it, builds use the cache without the network, a fresh cache
//! gives the same files, and a tag moved since it was locked is refused.
//! The repositories are folders the test makes, fetched with `file://`
//! addresses, which `CROFT_ALLOW_FILE_PACKAGES` allows for tests only.
//! Skipped where there's no git or C compiler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `money`.
const MONEY: [(&str, &str); 3] = [
    (
        "croft.toml",
        "[package]\nname = \"money\"\nversion = \"0.1.0\"\n",
    ),
    (
        "rates.croft",
        "context Rates {\n  export { rate }\n\n  fn rate(): Int = 5\n}\n",
    ),
    (
        "pricing.croft",
        "context Pricing {\n  export { price }\n\n  import { rate } from Rates\n\n  fn price(count: Int): Int = count * rate()\n}\n",
    ),
];

/// A shop that prices three things with `money`.
const SHOP: &str = "\
context Till {
  export { Checkout }

  import { price } from Money.Pricing

  service Checkout {
    export { run }

    fn run() {
      calls { Console }
    } = {
      let total = price(3)

      Console.print(\"{total}\")
    }
  }
}

domain Shop {
  contexts {
    Till uses Money.Pricing
  }

  import { Checkout } from Till
} = {
  Checkout.run()
}
";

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

/// A fresh folder with `money` as a git repository tagged `v0.1.0`, an
/// empty package cache, and `shop`, which doesn't use `money` yet.
fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "croft_cli_git_packages_{name}_{}",
        std::process::id()
    ));
    fs::remove_dir_all(&root).ok();

    let money = root.join("money");
    fs::create_dir_all(&money).unwrap();

    for (file, text) in MONEY {
        fs::write(money.join(file), text).unwrap();
    }

    git(&money, &["init", "--quiet"]);
    commit(&money, "the first version");
    git(&money, &["tag", "v0.1.0"]);

    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    fs::write(shop.join("shop.croft"), SHOP).unwrap();
    fs::write(
        shop.join("croft.toml"),
        "[package]\nname = \"shop\"\n\n[target.desktop]\n",
    )
    .unwrap();

    root
}

/// Commits everything in `repository`.
fn commit(repository: &Path, message: &str) {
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
            "-m",
            message,
        ],
    );
}

/// Runs git in `repository`, which must succeed, and gives what it printed.
fn git(repository: &Path, arguments: &[&str]) -> String {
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

    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Runs `croft` with `arguments`, its package cache in the workspace.
fn croft(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(arguments)
        .env("CROFT_PACKAGES", root.join("cache"))
        .env("CROFT_ALLOW_FILE_PACKAGES", "1")
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// What a command wrote to standard output and standard error.
fn printed(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The `file://` address of the folder at `path`.
fn address(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// `croft add` puts the newest version in croft.toml and its commit and
/// hash in croft.lock, then the program builds with it. With the package
/// in the cache, it builds without the repository.
#[test]
fn adds_a_package_and_builds_from_the_cache() {
    if !has_tools() {
        return;
    }

    let root = workspace("add");
    let shop = root.join("shop");
    let money = root.join("money");
    let shop_path = shop.to_string_lossy().into_owned();

    let added = croft(&root, &["add", &address(&money), &shop_path]);
    let (out, errors) = printed(&added);

    assert!(added.status.success(), "{errors}");
    assert!(out.starts_with("Added money 0.1.0 from file://"), "{out}");
    assert!(
        out.contains("money is all Croft. It has no native C."),
        "{out}"
    );

    let manifest = fs::read_to_string(shop.join("croft.toml")).unwrap();
    assert!(
        manifest.ends_with(&format!(
            "[dependencies]\nmoney = {{ git = \"{}\", version = \"0.1.0\" }}\n\n[target.desktop]\n",
            address(&money)
        )),
        "{manifest}"
    );

    let lock = fs::read_to_string(shop.join("croft.lock")).unwrap();
    let commit = git(&money, &["rev-parse", "v0.1.0"]);
    assert!(lock.contains(&format!("commit = \"{commit}\"")), "{lock}");
    assert!(lock.contains("hash = \"sha256:"), "{lock}");

    let ran = croft(&root, &["run", &shop_path]);
    let (out, errors) = printed(&ran);
    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "15\n");

    // Without the repository, the cache is enough.
    fs::rename(&money, root.join("money-away")).unwrap();

    let ran = croft(&root, &["run", &shop_path]);
    let (out, errors) = printed(&ran);
    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "15\n");

    fs::remove_dir_all(root).ok();
}

/// A fresh cache, as on another machine, fetches the same files that
/// croft.lock locked. Once the tag is moved, it's refused.
#[test]
fn refuses_a_tag_moved_since_it_was_locked() {
    if !has_tools() {
        return;
    }

    let root = workspace("moved");
    let shop = root.join("shop");
    let money = root.join("money");
    let shop_path = shop.to_string_lossy().into_owned();

    assert!(croft(&root, &["add", &address(&money), &shop_path])
        .status
        .success());
    let locked = fs::read_to_string(shop.join("croft.lock")).unwrap();

    fs::remove_dir_all(root.join("cache")).unwrap();

    let checked = croft(&root, &["check", &shop_path]);
    assert!(checked.status.success(), "{}", printed(&checked).1);
    assert_eq!(fs::read_to_string(shop.join("croft.lock")).unwrap(), locked);

    fs::write(
        money.join("rates.croft"),
        "context Rates {\n  export { rate }\n\n  fn rate(): Int = 6\n}\n",
    )
    .unwrap();
    // The moved tag points at a commit whose croft.toml has gone on to the
    // next version, which once hid the move behind a version mismatch.
    fs::write(
        money.join("croft.toml"),
        "[package]\nname = \"money\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();
    commit(&money, "a different rate");
    git(&money, &["tag", "--force", "v0.1.0"]);
    fs::remove_dir_all(root.join("cache")).unwrap();

    let checked = croft(&root, &["check", &shop_path]);
    let (_, errors) = printed(&checked);

    assert!(!checked.status.success());
    assert!(
        errors
            .contains("the tag `v0.1.0` of package `money` has moved since croft.lock was written"),
        "{errors}"
    );

    // Once the tag is back where croft.lock says, the cache, which saw it
    // moved, still builds from the locked commit.
    git(&money, &["tag", "--force", "v0.1.0", "HEAD~1"]);

    let checked = croft(&root, &["check", &shop_path]);
    assert!(checked.status.success(), "{}", printed(&checked).1);

    fs::remove_dir_all(root).ok();
}

/// Only `https` and `ssh` addresses are fetched, so `croft add` refuses
/// a `file` address outside Croft's own tests.
#[test]
fn adds_only_from_https_and_ssh() {
    if !has_tools() {
        return;
    }

    let root = workspace("refused");
    let shop_path = root.join("shop").to_string_lossy().into_owned();
    let money = address(&root.join("money"));

    let added = Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(["add", &money, &shop_path])
        .env("CROFT_PACKAGES", root.join("cache"))
        .env_remove("CROFT_ALLOW_FILE_PACKAGES")
        .output()
        .expect("croft runs");

    let (_, errors) = printed(&added);

    assert!(!added.status.success());
    assert!(
        errors.contains("Croft only fetches from `https://` and `ssh://` addresses"),
        "{errors}"
    );
    assert!(!root.join("cache").exists());

    fs::remove_dir_all(root).ok();
}
