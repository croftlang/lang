// Checks, compiles and formats code nested as deep as the parser allows in
// the WebAssembly build, the way the playground loads it, so every kind of
// nesting fits the module's stack and the engine's. It also checks the
// module's stack is big enough that the engine's runs out first, so code
// that recurses too deep throws a `RangeError` the page can catch instead of
// running off the start of memory.
//
// cargo build --profile wasm --target wasm32-unknown-unknown -p croft_wasm
// node crates/croft_wasm/tests/nesting.mjs target/wasm32-unknown-unknown/wasm/croft_wasm.wasm

import { readFileSync } from "node:fs";

// The most levels code may nest, as in croft_syntax's parser.
const MOST_NESTING = 256;

// The least stack the module may have, as croft_wasm's build.rs sets it.
const LEAST_STACK = 2 * 1024 * 1024;

const bytes = readFileSync(process.argv[2]);

// Reads an unsigned LEB128 number at `at` in `bytes`, giving its value and
// where the next field starts.
function unsigned(bytes, at) {
  let value = 0;
  let shift = 0;

  while (true) {
    const byte = bytes[at];
    at += 1;
    value += (byte & 0x7f) * 2 ** shift;
    shift += 7;

    if ((byte & 0x80) === 0) {
      return { value, at };
    }
  }
}

// The module's stack size: the stack comes first in memory and grows down,
// so the stack pointer, the module's first global, starts at its size.
function stackSize(bytes) {
  const globals = 6;
  const i32 = 0x7f;
  const i32Const = 0x41;
  let at = 8;

  while (at < bytes.length) {
    const section = bytes[at];
    const length = unsigned(bytes, at + 1);
    at = length.at;

    if (section !== globals) {
      at += length.value;
      continue;
    }

    const count = unsigned(bytes, at);
    const type = bytes[count.at];
    const mutable = bytes[count.at + 1];
    const operation = bytes[count.at + 2];

    if (count.value === 0 || type !== i32 || mutable !== 1 || operation !== i32Const) {
      return null;
    }

    return unsigned(bytes, count.at + 3).value;
  }

  return null;
}

// `inner` inside `depth` of `open` and `close`.
function deep(open, close, depth, inner) {
  return `${open.repeat(depth)}${inner}${close.repeat(depth)}`;
}

// `MOST_NESTING` links of `operator` between `x`s.
function chain(operator) {
  return Array(MOST_NESTING + 1).fill("x").join(operator);
}

// A program whose `f` has `signature` and `body`, a `same` for it to call,
// and a service for the target's `main` to start at.
function program(signature, body) {
  return `context Deep {
  import { to_upper } from Std.Text
  export { f }

  ${signature} = ${body}

  fn same(x: Int): Int = x

  service Start {
    fn run(): Unit {
      calls { Console }
    } = {
      Console.print("deep")
    }
  }
}
`;
}

// A `croft.toml` whose one target starts at `Deep.Start.run`.
const MANIFEST = `[package]
name = "deep"

[target.desktop]
main = "Deep.Start.run"
`;

// Each kind of nesting, as deep as allowed. A call or a method call adds two
// levels, one for the call and one for what's inside it. The guards sit in
// the function's block, and the innermost guard's condition is one level
// deeper than the guard.
const programs = {
  brackets: program("fn f(x: Int): Int", deep("(", ")", MOST_NESTING, "x")),
  blocks: program("fn f(x: Int): Int", deep("{ ", " }", MOST_NESTING, "x")),
  guards: program(
    "fn f(x: Int): Int",
    `{\n${deep("if x > 0 {\n", "}\n", MOST_NESTING - 2, "1\n")}2\n}`,
  ),
  "minus signs": program("fn f(x: Int): Int", `${"- ".repeat(MOST_NESTING)}x`),
  "not signs": program("fn f(x: Bool): Bool", `${"!".repeat(MOST_NESTING)}x`),
  lists: program(
    `fn f(x: Int): ${deep("List<", ">", MOST_NESTING, "Int")}`,
    deep("[", "]", MOST_NESTING, "x"),
  ),
  calls: program("fn f(x: Int): Int", deep("same(", ")", MOST_NESTING / 2, "x")),
  "a chain of `+`": program("fn f(x: Int): Int", chain(" + ")),
  "a chain of `*`": program("fn f(x: Int): Int", chain(" * ")),
  "a chain of `&&`": program("fn f(x: Bool): Bool", chain(" && ")),
  "a chain of methods": program(
    "fn f(x: String): String",
    `x${".to_upper()".repeat(MOST_NESTING / 2)}`,
  ),
  types: program(`fn f(x: ${deep("List<", ">", MOST_NESTING, "Int")}): Int`, "1"),
  patterns: program(
    `fn f(x: ${deep("Option<", ">", MOST_NESTING - 1, "Int")}): Int`,
    `match x {\n${deep("Some(", ")", MOST_NESTING - 1, "v")} -> 1\n_ -> 2\n}`,
  ),
};

// Sends `request` to a fresh instance and reads the response.
async function send(request) {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const { memory, alloc, dealloc, handle, response_len } = instance.exports;

  const encoded = new TextEncoder().encode(JSON.stringify(request));
  const pointer = alloc(encoded.length);
  new Uint8Array(memory.buffer, pointer, encoded.length).set(encoded);

  const at = handle(pointer, encoded.length);
  const response = JSON.parse(
    new TextDecoder().decode(new Uint8Array(memory.buffer, at, response_len())),
  );
  dealloc(pointer, encoded.length);

  return response;
}

let failures = 0;

const stack = stackSize(bytes);

if (stack === null || stack < LEAST_STACK) {
  failures += 1;
  console.error(`the module's stack is ${stack} bytes, less than ${LEAST_STACK}`);
}

for (const [kind, text] of Object.entries(programs)) {
  for (const command of ["check", "compile", "format"]) {
    let problem;

    try {
      const files = [
        { name: "main.croft", text },
        { name: "croft.toml", text: MANIFEST },
      ];
      const response = await send({ command, files });

      if (!response.ok) {
        problem = JSON.stringify(response.diagnostics[0] ?? response.error);
      }
    } catch (error) {
      problem = `${error.constructor.name}: ${error.message}`;
    }

    if (problem) {
      failures += 1;
      console.error(`${kind}, ${command}: ${problem}`);
    }
  }
}

if (failures > 0) {
  process.exit(1);
}

console.log(
  `${Object.keys(programs).length} kinds of nesting fit, ${MOST_NESTING} levels deep, in a ${stack / 1024} KiB stack`,
);
