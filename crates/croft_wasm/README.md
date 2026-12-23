# croft_wasm

The Croft compiler built as WebAssembly, so a web page can check, compile and
format Croft without a server. The playground on
[croftlang.com](https://croftlang.com) runs it.

## Building

```sh
rustup target add wasm32-unknown-unknown
cargo build --profile wasm --target wasm32-unknown-unknown -p croft_wasm
```

That writes `target/wasm32-unknown-unknown/wasm/croft_wasm.wasm`. The `wasm`
profile in the workspace `Cargo.toml` optimises for size. The module imports
nothing, so `WebAssembly.instantiate(bytes, {})` loads it. `build.rs` gives it
a 2 MiB stack, so code that recurses too deep runs out of the engine's stack
first and throws a `RangeError` the page can catch.

## Testing

`cargo test -p croft_wasm` runs the requests natively. To run the built
module the way a page does, with Node:

```sh
node crates/croft_wasm/tests/nesting.mjs target/wasm32-unknown-unknown/wasm/croft_wasm.wasm
```

It checks, compiles and formats code nested as deep as the parser allows, so
it fails if that stops fitting the module's stack or the engine's, and checks
the module's stack is still 2 MiB.

## Exports

There's no binding generator: the page talks to the module through four plain
functions and its `memory`, passing JSON both ways.

| Export | What it does |
| --- | --- |
| `alloc(len: u32) -> *mut u8` | Makes room for `len` bytes, for the request. |
| `dealloc(ptr: *mut u8, len: u32)` | Frees what `alloc` made, given the same `len`. |
| `handle(ptr: *const u8, len: u32) -> *const u8` | Answers the UTF-8 JSON request at `ptr` and gives back where the UTF-8 JSON response starts. The response stays there until the next call. |
| `response_len() -> u32` | How many bytes long the last response is. |

```js
const { instance } = await WebAssembly.instantiate(bytes, {});
const { memory, alloc, dealloc, handle, response_len } = instance.exports;

const request = new TextEncoder().encode(JSON.stringify({ command: "check", files }));
const pointer = alloc(request.length);
new Uint8Array(memory.buffer, pointer, request.length).set(request);

const at = handle(pointer, request.length);
const response = JSON.parse(
  new TextDecoder().decode(new Uint8Array(memory.buffer, at, response_len())),
);
dealloc(pointer, request.length);
```

Read the response before calling `handle` again. In Rust, the same work is
`croft_wasm::handle_request(&str) -> String`.

## Request

```json
{
  "command": "compile",
  "files": [
    { "name": "main.croft", "text": "..." },
    { "name": "croft.toml", "text": "..." }
  ],
  "target": null
}
```

- `command` is `check`, `compile`, `format` or `version`.
- `files` are the program's source files. A file called `croft.toml` is its
  project file; without one, the program runs its `main` on the `desktop`
  target, as `croft run` does.
- `target` is the target to compile for. Leave it out or `null` when there's
  only one.
- `file`, for `format` only, names the file to format. Without it, the first
  file is formatted.

## Response

Every response has:

- `ok`: `true` when the command worked and nothing's wrong with the program.
- `version`: the compiler's version, such as `0.4.8`.
- `diagnostics`: each error, as
  `{ "file", "line", "column", "message", "rendered" }`. `file` is `null` for
  an error about the default `croft.toml`. `rendered` is exactly what
  `croft check` prints for it, source line and caret included.
- `summary`: the `1 error found` line `croft check` ends with, or `null`.
- `error`: what went wrong that isn't about a place in the program (a request
  that isn't valid JSON, an unknown command, a target that can't be chosen, a
  code generation error), or `null`.

Then, by command:

- `check`: `modules`, how many modules the program has, leaving out the
  standard modules.
- `compile`: `target`, the target the C was written for; `files`, every file
  the compiler wrote as `{ "name", "contents" }` (`program.c`, `program.h`,
  `croft.h`, `croft_runtime.c` and the C of any standard adapter with the
  header that declares its natives, such as `croft_files.c` and
  `croft_files.h`); and `links`, what the program has to be linked with for
  the standard adapters it binds, such as `["-lcurl"]` for `std.curl_http`. A page
  that can't link a library can refuse those programs.
- `format`: `text`, the formatted file, or a diagnostic when it doesn't parse.
