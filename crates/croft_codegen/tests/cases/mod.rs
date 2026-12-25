//! The programs the 8-bit tests build, z88dk.rs for the Z80 and cc65.rs
//! for the 6502, and the arguments each run is given. They're the same
//! arguments the desktop tests in run.rs give, so every machine is asked
//! the same questions.

/// The programs in `tests/programs` that need no files or network, and
/// that zsdcc builds in a minute or two. The ones in `SLOW_ON_ZSDCC` run
/// too, but take zsdcc from several minutes to a quarter of an hour each.
///
/// They're listed slowest first, as zsdcc took on a 4-core machine, so the
/// slow ones start straight away and the quick ones fill the gaps after.
/// Put a new program where its time fits.
pub const PROGRAMS: [&str; 62] = [
    "string_appends",
    "text_codes",
    "records_in_place",
    "list_split",
    "changes_in_place",
    "copied_in_parts",
    "bounded_strings",
    "c_names",
    "loop_counters",
    "results_in_place",
    "constraint_arguments",
    "format_codes",
    "error_fields_of_errors",
    "string_split_full",
    "list_set",
    "channels",
    "signatures",
    "long_items",
    "closures",
    "sorting_numbers",
    "borrowed_strings",
    "chains",
    "long_text",
    "results",
    "service_signatures",
    "narrow_numbers",
    "flags",
    "tasks",
    "unused_operations",
    "interpolation",
    "float_conversions",
    "generic_contexts",
    "mapped_map_keys",
    "whole_decimals",
    "constant_order",
    "generics",
    "string_part_ends",
    "float_ranges",
    "early_returns",
    "whole_floats",
    "places_past_room",
    "floats",
    "text_numbers",
    "failing_constraints",
    "float_text",
    "included_enums",
    "sizes",
    "number_patterns",
    "match_tables",
    "target_constants",
    "known_values",
    "constant_values",
    "call_ranges",
    "known_arguments",
    "inferred_ranges",
    "narrowed_constants",
    "known_results",
    "whole_constants",
    "narrow_clamps",
    "mixed_signs",
    "single_value_calls",
    "narrow_choices",
];

/// The programs that need no files or network, like `PROGRAMS`, that zsdcc
/// takes from several minutes to a quarter of an hour over, so z88dk.rs
/// leaves them out. cc65 builds them in a second, so cc65.rs runs them.
pub const SLOW_ON_ZSDCC: [&str; 6] = [
    "values",
    "more_lists",
    "more_text",
    "bounded_lists",
    "bounded_bytes",
    "encoding",
];

/// The arguments for each run of the `byte_index_ends` program: an index
/// at either end of `Int`, and one inside.
pub const BYTE_INDEX_ENDS: [&str; 3] = ["2147483647", "-2147483648", "4"];

/// The arguments for each run of the `repeat_counts` program: `repeat` and
/// `pad_left` given a number at either end of `Int`.
pub const REPEAT_COUNTS: [&str; 6] = [
    "repeat ab 6",
    "repeat ab 7",
    "repeat ab 2147483647",
    "repeat ab -2147483648",
    "pad ab -2147483648",
    "pad ab 2147483647",
];

/// The arguments for each run of the `arithmetic` program, the same as its
/// desktop test in run.rs gives.
pub const ARITHMETIC: [&str; 100] = [
    "add 2147483646 1",
    "add 2147483647 1",
    "subtract -2147483648 1",
    "multiply -65536 32768",
    "multiply 46341 46341",
    "multiply 65536 65536",
    "divide -7 2",
    "divide 10 0",
    "divide -2147483648 -1",
    "remainder -7 2",
    "remainder 5 0",
    "remainder -2147483648 -1",
    "negate -2147483648",
    "abs -2147483648",
    "shift 1 31",
    "sum 2147483647 1",
    "small_divide -7 2",
    "small_divide 7 2",
    "small_divide_negative -7 -2",
    "small_divide_negative 7 -2",
    "small_remainder -7 -2",
    "small_remainder 7 -2",
    "decimal_add 21474836 1",
    "decimal_add 30000000 0",
    "decimal_subtract -21474836 1",
    "decimal_negate 5 2",
    "decimal_times 1000 -3",
    "decimal_times 21474836 2",
    "decimal_multiply 50000 50000",
    "decimal_multiply 40000 500",
    "decimal_multiply -3 7",
    "decimal_divide 1 3",
    "decimal_divide 2 0",
    "add -1 -2147483647",
    "clamp 50 0 10",
    "clamp -5 0 10",
    "clamp 5 10 0",
    "pow 3 4",
    "pow 7 0",
    "pow -2 31",
    "pow 2 31",
    "pow 65536 2",
    "pow 2 -1",
    "sign -9",
    "sign 0",
    "checked_add 2 3",
    "checked_add 2147483647 1",
    "checked_subtract -2147483648 1",
    "checked_multiply 65536 32768",
    "checked_multiply -65536 32768",
    "decimal_clamp 0 3",
    "shift 1 40",
    "shift 1 -1",
    "shift_right -256 36",
    "ranged_add 2000000000 2000000000",
    "ranged_multiply 65535 65535",
    "ranged_negate -2147483648",
    "ranged_abs -2147483648",
    "ranged_get -5",
    "ranged_lowest 0",
    "ranged_lowest 100",
    "ranged_lowest_in_steps 0",
    "ranged_lowest_in_steps 100",
    "ranged_let -1000 46340",
    "ranged_let 934 46340",
    "ranged_let 935 46340",
    "ranged_let 1001 0",
    "ranged_let 0 46341",
    "steps 42 0",
    "steps 139967 0",
    "steps 0 -1",
    "steps 139968 0",
    "steps 42 100000",
    "steps 0 -100000",
    "steps 42 2147483647",
    "ranged_twice 100",
    "ranged_twice 101",
    "ranged_twice 32868",
    "hundredths_multiply 0.05 0.10",
    "hundredths_multiply 0.15 0.10",
    "hundredths_multiply -0.15 0.10",
    "hundredths_multiply 0.25 -0.10",
    "hundredths_multiply 21474836.47 1.00",
    "hundredths_multiply -21474836.48 1.00",
    "hundredths_multiply -21474836.48 -1.00",
    "hundredths_multiply 3932.22 5461.25",
    "hundredths_multiply -3932.22 5461.25",
    "hundredths_multiply 320.50 67004.17",
    "hundredths_multiply -320.50 67004.17",
    "hundredths_multiply 5994.79 7164.50",
    "hundredths_multiply 21474836.47 21474836.47",
    "hundredths_divide 0.01 2.00",
    "hundredths_divide 0.03 2.00",
    "hundredths_divide -2.00 3.00",
    "hundredths_divide 21474836.47 -1.00",
    "hundredths_divide -21474836.48 1.00",
    "hundredths_divide 8589934.59 0.40",
    "hundredths_divide -8589934.59 0.40",
    "hundredths_divide 21474836.47 0.01",
    "hundredths_divide 1.00 0.00",
];

/// The arguments for each run of the `byte_items` program, the same as its
/// desktop test in run.rs gives.
pub const BYTE_ITEMS: [&str; 9] = [
    "literal 7",
    "literal 300",
    "literal -1",
    "add 255",
    "add 300",
    "add -1",
    "set 0",
    "set 256",
    "set -2147483648",
];

/// The cases of the `long_arguments` program, the same as its desktop test
/// in run.rs runs.
pub const LONG_ARGUMENTS: [&str; 8] = [
    "fits",
    "text",
    "kept",
    "bytes",
    "adapter",
    "limited",
    "constraint",
    "print",
];

/// The cases of the `constraint_views` program, the same as its desktop
/// test in run.rs runs.
pub const CONSTRAINT_VIEWS: [&str; 12] = [
    "shout",
    "long_shout",
    "quiet_shout",
    "memo",
    "quiet_memo",
    "let",
    "result",
    "quiet_result",
    "brief",
    "begins",
    "bytes",
    "odd_bytes",
];

/// The cases of the `long_results` program, the same as its desktop test in
/// run.rs runs.
pub const LONG_RESULTS: [&str; 7] = [
    "fits", "function", "bytes", "capped", "early", "service", "adapter",
];

/// The cases of the `let_sizes` program, the same as its desktop test in
/// run.rs runs.
pub const LET_SIZES: [&str; 5] = [
    "text short data items",
    "text more",
    "short more",
    "data more",
    "items more",
];

/// The cases of the `inferred_results` program, the same as its desktop
/// test in run.rs runs.
pub const INFERRED_RESULTS: [&str; 5] = ["5", "12", "14", "15", "101"];

/// The cases of the `kept_ranges` program, the same as its desktop test in
/// run.rs runs.
pub const KEPT_RANGES: [&str; 6] = ["0 0", "300 50", "299 9", "-2 0", "299 51", "0 10"];

/// The cases of the `narrow_checks` program, the same as its desktop test
/// in run.rs runs.
pub const NARROW_CHECKS: [&str; 10] = [
    "40", "50", "51", "100", "101", "-1", "500", "501", "-500", "-501",
];

/// The cases of the `narrow_results` program, the same as its desktop test
/// in run.rs runs.
pub const NARROW_RESULTS: [&str; 6] = ["5", "50", "0", "99", "100", "-1"];

/// The cases of the `result_ranges` program, the same as its desktop test
/// in run.rs runs.
pub const RESULT_RANGES: [&str; 9] = [
    "capped 10",
    "capped 0",
    "capped 11",
    "capped -1",
    "scaled 10",
    "scaled 0",
    "scaled 11",
    "huge 7",
    "huge 8",
];

/// The cases of the `proven_ranges` program, the same as its desktop test
/// in run.rs runs.
pub const PROVEN_RANGES: [&str; 14] = [
    "square 3",
    "square 50",
    "square 51",
    "square -5",
    "square 200",
    "halved 100",
    "halved 101",
    "halved -1",
    "second 2",
    "second 4",
    "second 1",
    "second 0",
    "tripled 100",
    "tripled 101",
];

/// The cases of the `narrow_parameters` program, the same as its desktop
/// test in run.rs runs.
pub const NARROW_PARAMETERS: [&str; 16] = [
    "next 3",
    "next 127",
    "next 128",
    "next 32868",
    "next -1",
    "sums 5",
    "sums -7",
    "step 1000",
    "step 1001",
    "step 65537",
    "lets 0",
    "lets 1",
    "bytes 27",
    "bytes 28",
    "wide 60",
    "wide 66",
];

/// The cases of the `narrow_adapter_parameters` program, the same as its
/// desktop test in run.rs runs.
pub const NARROW_ADAPTER_PARAMETERS: [&str; 8] = [
    "put",
    "step 1000",
    "step 1001",
    "step 65537",
    "next 127",
    "next 128",
    "next 32868",
    "next -1",
];

/// The cases of the `lambda_ranges` program, the same as its desktop test
/// in run.rs runs.
pub const LAMBDA_RANGES: [&str; 18] = [
    "step 5",
    "step 100",
    "step 101",
    "step 500",
    "step -1",
    "direct 5",
    "direct 500",
    "mix 3 5",
    "mix 3 2",
    "mix 11 20",
    "size abcde",
    "size abcdef",
    "half 5",
    "half 6",
    "twice ab",
    "twice abc",
    "capped 100",
    "capped 101",
];

/// The cases of the `whole_text` program, the same as its desktop test in
/// run.rs runs.
pub const WHOLE_TEXT: [&str; 33] = [
    "natural 0",
    "natural 9",
    "natural 10",
    "natural 10000",
    "natural 65535",
    "natural 65536",
    "natural -1",
    "signed -32767",
    "signed 32767",
    "signed -10",
    "signed -1",
    "signed 0",
    "signed -32768",
    "small -9",
    "small 9",
    "small 0",
    "small 10",
    "wide 65536",
    "wide 9",
    "whole 2147483647",
    "whole -2147483648",
    "whole 1000000000",
    "whole 0",
    "whole -1",
    "whole -65536",
    "padded 42",
    "padded 65535",
    "count 7",
    "count 1234",
    "mixed 0",
    "mixed -32767 me",
    "mixed 32767 them",
    "mixed 5",
];
