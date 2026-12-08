// Checks, compiles and formats code nested as deep as the parser allows in
// the WebAssembly build, the way the playground loads it, so every kind of
// nesting fits the module's stack and the engine's.
//
// cargo build --profile wasm --target wasm32-unknown-unknown -p croft_wasm
// node crates/croft_wasm/tests/nesting.mjs target/wasm32-unknown-unknown/wasm/croft_wasm.wasm

import { readFileSync } from "node:fs";

// The most levels code may nest, as in croft_syntax's parser.
const MOST_NESTING = 256;

const bytes = readFileSync(process.argv[2]);

// `inner` inside `depth` of `open` and `close`.
function deep(open, close, depth, inner) {
  return `${open.repeat(depth)}${inner}${close.repeat(depth)}`;
}

// `MOST_NESTING` links of `operator` between `x`s.
function chain(operator) {
  return Array(MOST_NESTING + 1).fill("x").join(operator);
}

// A program whose `f` has `signature` and `body`.
function program(signature, body) {
  return `context Deep {
  import { to_upper } from Std.Text
  export { f }

  ${signature} = ${body}
}

domain Application {
  contexts { Deep }
  import { f } from Deep
  calls { Console }
} = {
  Console.print("deep")
}
`;
}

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
  calls: program("fn f(x: Int): Int", deep("f(", ")", MOST_NESTING / 2, "x")),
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

for (const [kind, text] of Object.entries(programs)) {
  for (const command of ["check", "compile", "format"]) {
    let problem;

    try {
      const response = await send({ command, files: [{ name: "main.croft", text }] });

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

console.log(`${Object.keys(programs).length} kinds of nesting fit, ${MOST_NESTING} levels deep`);
