//! The options that tell a target's C compiler what to make the code good
//! at, from the target's `optimise` in `croft.toml`.

use croft_analysis::Optimise;

use crate::measure::{is_cc65, is_z88dk};

/// The options `croft run` and `croft size` give `compiler` for a target's
/// `optimise`. GCC and Clang build for speed with `-O3` and for size with
/// `-Os`, and with `-O2` when the target doesn't say. z88dk's `zcc` takes
/// options of its own, and stops at `-Os`. Its peephole optimiser's highest
/// level, `-SO3`, made every test program a little smaller and faster, so
/// it builds for speed with that alone; `--opt-code-speed` made most of them
/// bigger and slower. It builds for size with `--opt-code-size` as well.
/// When the target doesn't say, it gets none, as before.
///
/// cc65's `cl65` takes neither GCC's options nor z88dk's, and stops at
/// `-O2` with "Unknown option". It builds for speed with all its
/// optimisations, `-Oirs`, and for size with register variables, `-Or`, as
/// Air's Commodore builds do, since inlining makes code bigger. When the
/// target doesn't say, it gets none.
pub fn optimise_options(compiler: &str, optimise: Option<Optimise>) -> &'static [&'static str] {
    if is_cc65(compiler) {
        return match optimise {
            None => &[],
            Some(Optimise::Speed) => &["-Oirs"],
            Some(Optimise::Size) => &["-Or"],
        };
    }

    if is_z88dk(compiler) {
        return match optimise {
            None => &[],
            Some(Optimise::Speed) => &["-SO3"],
            Some(Optimise::Size) => &["--opt-code-size", "-SO3"],
        };
    }

    match optimise {
        None => &["-O2"],
        Some(Optimise::Speed) => &["-O3"],
        Some(Optimise::Size) => &["-Os"],
    }
}

#[cfg(test)]
mod tests {
    use croft_analysis::Optimise;

    use super::optimise_options;

    /// GCC and Clang build at `-O2` unless the target asks for speed or size.
    #[test]
    fn gcc_and_clang_build_for_speed_or_size() {
        for compiler in ["cc", "clang", "m68k-atari-mint-gcc"] {
            assert_eq!(optimise_options(compiler, None), ["-O2"]);
            assert_eq!(optimise_options(compiler, Some(Optimise::Speed)), ["-O3"]);
            assert_eq!(optimise_options(compiler, Some(Optimise::Size)), ["-Os"]);
        }
    }

    /// z88dk gets its own options, and none when the target doesn't say.
    #[test]
    fn z88dk_builds_for_speed_or_size_with_its_own_options() {
        let zcc = "zcc +zx -compiler=sdcc";

        assert!(optimise_options(zcc, None).is_empty());
        assert_eq!(optimise_options(zcc, Some(Optimise::Speed)), ["-SO3"]);
        assert_eq!(
            optimise_options(zcc, Some(Optimise::Size)),
            ["--opt-code-size", "-SO3"]
        );
    }

    /// cc65's `cl65` gets options of its own: none when the target doesn't
    /// say, all its optimisations for speed, and register variables for size.
    #[test]
    fn cl65_builds_for_speed_or_size_with_its_own_options() {
        let cl65 = "cl65 -t c64";

        assert!(optimise_options(cl65, None).is_empty());
        assert_eq!(optimise_options(cl65, Some(Optimise::Speed)), ["-Oirs"]);
        assert_eq!(optimise_options(cl65, Some(Optimise::Size)), ["-Or"]);
    }
}
