//! A project that uses a package from a folder beside it: `croft run`
//! builds the package's contexts into the program, and `croft check` says
//! what's wrong with the way a package is listed. Skipped where there's no
//! C compiler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `money`: `Pricing` uses `Rates` by its plain name, and
/// exports `refund`, which the shop never calls. C outside the program may
/// call its `audit`.
const MONEY: [(&str, &str); 3] = [
    (
        "croft.toml",
        "[package]\nname = \"money\"\nversion = \"0.1.0\"\n",
    ),
    (
        "rates.croft",
        "module rates\n\n@export\nfn rate(): Int { 5 }\n",
    ),
    (
        "pricing.croft",
        "module pricing\n\nimport { rate } from rates\n\n@export\nstruct Price { pence: Int }\n\n@export\nfn price(count: Int): Price { Price { pence: count * rate() } }\n\n@export\nfn refund(price: Price): Int { 0 - price.pence }\n\n@extern\nfn audit(pence: Int): Int { pence * 2 }\n",
    ),
];

/// A shop that prices three things with `money`.
const SHOP: &str = "\
module till

import { print } from std.console
import { price } from money.pricing

@export
fn run() {
  let total = price(3)

  print(\"{total.pence}\")
}
";

/// The shop's `croft.toml`, using `money` from `path`.
fn shop_manifest(path: &str) -> String {
    format!("[package]\nname = \"shop\"\n\n[dependencies]\nmoney = {{ path = \"{path}\" }}\n\n[target.desktop]\nmain = \"till.run\"\n")
}

/// A fresh folder holding `shop` and the package at `money_folder` inside
/// it, the shop using it from `path`.
fn workspace(name: &str, money_folder: &str, path: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("croft_cli_packages_{name}_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    fs::write(shop.join("shop.croft"), SHOP).unwrap();
    fs::write(shop.join("croft.toml"), shop_manifest(path)).unwrap();

    let money = root.join(money_folder);
    fs::create_dir_all(&money).unwrap();

    for (file, text) in MONEY {
        fs::write(money.join(file), text).unwrap();
    }

    root
}

/// Runs a `croft` command on `folder`, with `CC` unset.
fn croft(command: &str, folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg(command)
        .arg(folder)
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

/// Whether a C compiler named `cc` is installed.
fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The package's contexts are built into the program, and their C names
/// start with the package's prefix. A function the package exports that
/// the program never calls is left out: a package's exports are for the
/// Croft that uses it. Its `@extern` function is kept for C outside the
/// program, as one in the program's own modules is.
#[test]
fn runs_a_program_with_a_package_beside_it() {
    if !has_c_compiler() {
        return;
    }

    let root = workspace("beside", "money", "../money");
    let shop = root.join("shop");

    let ran = croft("run", &shop);
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "15\n");

    let c = fs::read_to_string(shop.join("target/croft/desktop/program.c")).unwrap();
    assert!(c.contains("money_pricing_price"), "{c}");
    assert!(c.contains("money_rates_rate"), "{c}");
    assert!(!c.contains("money_pricing_refund"), "{c}");
    assert!(
        c.contains("void money_pricing_audit(croft_int p_pence, croft_int *out)"),
        "{c}"
    );

    fs::remove_dir_all(root).ok();
}

/// A package kept inside the project's folder is read only as the
/// package, so its contexts aren't the project's own as well.
#[test]
fn reads_a_package_inside_the_project_once() {
    let root = workspace("inside", "shop/vendor/money", "vendor/money");

    let checked = croft("check", &root.join("shop"));
    let (out, errors) = printed(&checked);

    assert!(checked.status.success(), "{errors}");
    assert!(out.contains(": 3 modules, no errors"), "{out}");

    fs::remove_dir_all(root).ok();
}

/// A package is listed by the name its own croft.toml gives it, in a
/// folder that holds one.
#[test]
fn says_what_is_wrong_with_a_listed_package() {
    let root = workspace("wrong", "money", "../money");
    let shop = root.join("shop");

    let wrong = [
        (
            "../cash",
            "croft.toml says package `money` is in `../cash`, but there's no folder there",
        ),
        (
            "../shop",
            "`money` is called `shop` in its croft.toml: use that name in [dependencies]",
        ),
    ];

    for (path, message) in wrong {
        fs::write(shop.join("croft.toml"), shop_manifest(path)).unwrap();

        let checked = croft("check", &shop);
        let (_, errors) = printed(&checked);

        assert!(!checked.status.success());
        assert!(errors.contains(message), "{errors}");
    }

    fs::remove_file(root.join("money/croft.toml")).unwrap();
    fs::write(shop.join("croft.toml"), shop_manifest("../money")).unwrap();

    let (_, errors) = printed(&croft("check", &shop));
    assert!(
        errors.contains("`../money` has no croft.toml, so it isn't a package: package `money` needs one that names it"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}

/// The package `beeper`: `sound` declares a port, and two modules fill it,
/// `loud` naming the port with the package in front and `quiet` without.
const BEEPER: [(&str, &str); 4] = [
    (
        "croft.toml",
        "[package]\nname = \"beeper\"\nversion = \"0.1.0\"\n",
    ),
    (
        "sound.croft",
        "module sound\n\n@export\n@port\nfn beep(pitch: Int)\n",
    ),
    (
        "loud.croft",
        "module loud\n\nimport { print } from std.console\n\n@adapter(beeper.sound.beep)\nfn beep(pitch: Int) {\n  print(\"BEEP {pitch}\")\n}\n",
    ),
    (
        "quiet.croft",
        "module quiet\n\nimport { print } from std.console\n\n@adapter(sound.beep)\nfn beep(pitch: Int) {\n  print(\"beep {pitch}\")\n}\n",
    ),
];

/// Inside a package, an adapter names its port by the module's name in the
/// package, `sound.beep`, or by its full name, `beeper.sound.beep`, both
/// when the package is checked on its own and when a program uses it.
#[test]
fn an_adapter_in_a_package_names_its_port_either_way() {
    let root =
        std::env::temp_dir().join(format!("croft_cli_packages_beeper_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    let beeper = root.join("beeper");
    fs::create_dir_all(&beeper).unwrap();

    for (file, text) in BEEPER {
        fs::write(beeper.join(file), text).unwrap();
    }

    let checked = croft("check", &beeper);
    let (_, errors) = printed(&checked);
    assert!(checked.status.success(), "{errors}");

    let game = root.join("game");
    fs::create_dir_all(&game).unwrap();
    fs::write(
        game.join("main.croft"),
        "import { beep } from beeper.sound\n\n@io\nfn main() {\n  beep(7)\n}\n",
    )
    .unwrap();

    for (adapters, expected) in [("loud", "BEEP 7\n"), ("quiet", "beep 7\n")] {
        let manifest = format!(
            "[package]\nname = \"game\"\n\n[dependencies]\nbeeper = {{ path = \"../beeper\" }}\n\n\
             [target.desktop.adapters]\nbeeper.sound.beep = \"beeper.{adapters}.beep\"\n"
        );

        fs::write(game.join("croft.toml"), manifest).unwrap();

        let checked = croft("check", &game);
        let (_, errors) = printed(&checked);
        assert!(checked.status.success(), "{adapters}: {errors}");

        if !has_c_compiler() {
            continue;
        }

        let ran = croft("run", &game);
        let (out, errors) = printed(&ran);

        assert!(ran.status.success(), "{adapters}: {errors}");
        assert_eq!(out, expected);
    }

    fs::remove_dir_all(root).ok();
}

/// A package whose croft.toml still names its C in an `[adapter.<module>]`
/// table is refused, saying its adapters name their C now.
#[test]
fn refuses_a_package_with_an_adapter_table() {
    let root = workspace("adapter_table", "money", "../money");

    fs::write(
        root.join("money/croft.toml"),
        "[package]\nname = \"money\"\nversion = \"0.1.0\"\n\n[adapter.c_rates]\nnative = [\"rates.c\"]\n",
    )
    .unwrap();

    let checked = croft("check", &root.join("shop"));
    let (out, errors) = printed(&checked);

    assert!(!checked.status.success(), "{out}");
    assert!(
        errors.contains("package `money` names its C in `[adapter.c_rates]` in its croft.toml, which Croft doesn't read any more: an adapter names its own C now, as in `@adapter(<module>.<port>, native: [\"<file>.c\"])` in the package's source, with paths read from the folder of the adapter's file. C for one machine goes on an adapter of its own, which the adapters table of that machine's target takes. Use a version of `money` written that way"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}
