//! The stack budget: whether the deepest stack the size report works out
//! fits the bytes the target's `stack` in `croft.toml` gives it, or 1 MiB
//! when it sets none. `croft compile`, `croft run` and `croft size` check it,
//! so a program that would run out of stack fails before it's built.

use croft_analysis::{TargetConfig, DEFAULT_STACK};
use croft_codegen::Stack;

/// The bytes a target's stack may take, and whether the target said so
/// itself or got the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackLimit {
    pub bytes: u32,
    pub set: bool,
}

impl StackLimit {
    /// The limit for a target: its `stack`, or the default when it has
    /// none or there's no target to read.
    pub fn of(config: Option<&TargetConfig>) -> StackLimit {
        match config.and_then(|config| config.stack) {
            Some(bytes) => StackLimit { bytes, set: true },
            None => StackLimit {
                bytes: DEFAULT_STACK,
                set: false,
            },
        }
    }
}

/// Whether the deepest `stack` fits `limit` on `target`. Over it, this
/// fails naming the chain of calls and the function on it whose own frame
/// is largest, and says how to make room. A stack with no limit isn't
/// checked here: `croft check` stops a function calling itself, and `croft
/// size` reports any loop left against `memory`.
pub fn fits(stack: &Stack, limit: StackLimit, target: &str) -> Result<(), String> {
    let Stack::Deepest {
        bytes,
        calls,
        largest,
    } = stack
    else {
        return Ok(());
    };

    let most = i64::from(limit.bytes);

    if *bytes <= most {
        return Ok(());
    }

    let calls: Vec<String> = calls.iter().map(|call| format!("`{call}`")).collect();

    let whose = match limit.set {
        true => format!("its stack of {most}"),
        false => format!("the default stack of {most}"),
    };

    let raise = match limit.set {
        true => format!("raise `stack` under `[target.{target}]` in croft.toml"),
        false => format!(
            "set a larger `stack` under `[target.{target}]` in croft.toml if the target has room"
        ),
    };

    let (largest, smaller) = match largest {
        Some(frame) => (
            format!(", where `{}` alone takes {}", frame.function, frame.bytes),
            format!("Make the values in `{}` smaller", frame.function),
        ),
        None => (String::new(), "Make the values on it smaller".to_string()),
    };

    Err(format!(
        "the deepest stack on `{target}` takes at least {bytes} bytes, {} more than {whose}: \
         {}{largest}. {smaller}, such as with a shorter `Length`, or {raise}",
        bytes - most,
        calls.join(" > "),
    ))
}

/// Tests for checking the stack against its limit.
#[cfg(test)]
mod tests {
    use croft_codegen::{FrameSize, Stack};

    use super::{fits, StackLimit};

    /// A chain of calls whose frames take 6000 bytes, most of them in
    /// `Shop_restock`.
    fn stack() -> Stack {
        Stack::Deepest {
            bytes: 6000,
            calls: vec!["main".to_string(), "Shop_restock".to_string()],
            largest: Some(FrameSize {
                function: "Shop_restock".to_string(),
                bytes: 5990,
            }),
        }
    }

    /// A stack within its limit fits, and one over it names the chain, its
    /// largest frame, and the target's own `stack` to raise.
    #[test]
    fn fails_over_the_targets_stack() {
        let limit = StackLimit {
            bytes: 6000,
            set: true,
        };

        assert_eq!(fits(&stack(), limit, "small"), Ok(()));

        let limit = StackLimit {
            bytes: 4000,
            set: true,
        };

        assert_eq!(
            fits(&stack(), limit, "small"),
            Err(
                "the deepest stack on `small` takes at least 6000 bytes, 2000 more than its \
                 stack of 4000: `main` > `Shop_restock`, where `Shop_restock` alone takes \
                 5990. Make the values in `Shop_restock` smaller, such as with a shorter \
                 `Length`, or raise `stack` under `[target.small]` in croft.toml"
                    .to_string()
            )
        );
    }

    /// Over the default, the message says it's the default and how to set
    /// one.
    #[test]
    fn says_when_the_limit_is_the_default() {
        let limit = StackLimit {
            bytes: 4000,
            set: false,
        };

        let message = fits(&stack(), limit, "desktop").unwrap_err();

        assert!(
            message.contains("2000 more than the default stack of 4000: "),
            "{message}"
        );
        assert!(
            message.ends_with(
                "or set a larger `stack` under `[target.desktop]` in croft.toml if the target \
                 has room"
            ),
            "{message}"
        );
    }
}
