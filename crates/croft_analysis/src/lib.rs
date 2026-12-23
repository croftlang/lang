//! Checking Croft programs: merging files, resolving names and checking declarations.

pub mod builtin_member_docs;
pub mod builtin_members;
pub mod builtins;
pub mod check;
pub mod diagnostics;
pub mod facts;
pub mod formatting;
pub mod generics;
pub mod manifest;
pub mod naming;
pub mod native;
pub mod packages;
pub mod program;
pub mod sources;
pub mod standard;
pub mod symbols;
pub mod types;

pub use builtin_member_docs::{built_in_member, BuiltInMember};
pub use builtin_members::built_in_members;
pub use builtins::built_in_doc;
pub use check::{
    analyze, analyze_target, check, target_values, whole_binary, whole_unary, Analysis, Model,
    Operation, VariantInfo,
};
pub use diagnostics::{error_summary, no_manifest_note, render_diagnostic};
pub use facts::{
    BuiltinName, ContextName, Facts, LocalName, Meaning, Member, MemberKind, Reference, WholeFloat,
    WrittenLength,
};
pub use manifest::{
    ConstantSetting, Manifest, Optimise, SettingValue, TargetConfig, DEFAULT_MANIFEST_SOURCE,
    DEFAULT_STACK, DEFAULT_TARGET, LARGEST_MAX_LENGTH, MANIFEST_FILE, MAX_LENGTH_IN_16_BITS,
};
pub use native::{AdapterC, NativeFile, TargetC};
pub use program::{Context, Program};
pub use sources::{check_for_target, check_sources, check_sources_at, Source};
pub use types::{Type, MAX_PLACES, MAX_SHIFT};
