# Glossary

The shared language for Croft. These terms mean the same thing in the language,
the compiler's code, error messages and conversation. If a new concept needs a
name, add it here first.

Examples come from Snake, a small game where a snake moves round a grid,
eating food and growing until it hits a wall or itself. It's the test fixture
in `tests/fixtures/snake`.

## Structure

### Module
A named group of declarations, such as `snake` for the game or `platform`
for the machine it runs on. A module's name is lowercase, with `_` between
words. A file says which module it's in with its
[header line](#header-line), `module snake`, and every file with the same
header line is part of that module, wherever it sits in the project. A file
without one is in the [root module](#root-module). A module's declarations
are private to it unless they have [`@export`](#export) above them, and the
files of a module see each other's declarations, and what any of them
imports, with no import of their own.

### Root module
The module of the files that have no header line. It's named after the
package, the `name` under `[package]` in croft.toml, or `main` when there's
no croft.toml. The project's other modules import from it by that name:
`import { label } from snake` in a project whose package is `snake`. The
program starts at the root module's [`main`](#main).

### Header line
The line at the top of a file, below any comments, that says which module
the file is in: `module snake`. It's the only header line Croft has. It's
not a C header file, such as the `program.h` Croft writes.

### Decorator
A line above a declaration that starts with `@` and says something about
it, such as `@export`. It can take arguments in brackets after its name,
and each argument is a name, such as `limit` or `snake.tile`, or a literal.
Croft knows seven: [`@export`](#export), [`@extern`](#extern), [`@io`](#io),
[`@port`](#port), [`@adapter`](#adapter), [`@task`](#task) and
[`@constraint`](#constraint). Any other is an error. A declaration can have several on the lines above it, never on the declaration's own line, and those sharing a line have commas between them; `croft fmt` puts them in the order `@export`, `@extern`, `@constraint`, `@port`, `@adapter`, `@task`, `@io`:

```croft
@export, @port
fn pressed(): Key
```

Everything with parameters that gets called is a function written with `fn`,
and a decorator above it says when, where or by whom it's called. `@port`
says each target's adapter gives its body, `@task` says `spawn` starts it,
and `@constraint` says the checker calls it on values. A keyword makes
something that isn't a function: a `struct`, an `error`, an `enum`, a
`const`, a `module`, a `channel` or a `signature`. A [named
signature](#signature) is a type, and the function passed in for it is what's
called.

### Export
`@export` on the line above a declaration lets other modules use it:

```croft
module snake

@export
struct Position {
  column: Int & Range(0, 9)
  row: Int & Range(0, 5)
}
```

Anything without it is private to its module. A port needs it too before
an adapter in another module can fill it, as `@adapter(snake.tile)` names
`snake`'s `tile`.

A module that uses an exported function must be able to use what it takes
and gives back, so each type its own module declares in an exported
function's parameters or result needs `@export` too. Otherwise it's an
error that names the type, such as "exported function `first` gives back
`Cell`, which isn't exported". The same goes for a `@port` function and a
named signature.

`@export` only says who may use a declaration. Every call to an exported
function is still Croft the compiler can see, so it's built like any other
function. Its sizes are worked out from its body and its calls, as a private
function's are, and it's left out of `program.c` when nothing calls it. A function C
outside the program calls needs [`@extern`](#extern).

### Extern
`@extern` on the line above a function lets C outside the program call it,
such as a host's shim around a WebAssembly build or a test harness:

```croft
module worker

@extern
fn add(a: Int, b: Int): Int {
  a + b
}
```

An `@extern` function is always kept in `program.c`, under its C name
(`worker_add` here), even when nothing in Croft calls it. C's calls are out
of the compiler's sight, so its parameters and result keep the sizes
written on them rather than ones worked out from Croft's calls. C may pass it
any number, so it takes each whole number as a `croft_int` and checks every
argument itself. It goes on a function with a body and no type parameters,
not on a `@port`, `@adapter` or `@task` function or a named signature.
Since C calls it by that C name, a header beside an adapter's C that
declares the same name is a `croft check` error saying to rename one of
them (see [Native](#native)).

`@extern` doesn't let other modules use the function: write `@export`
above it too for that. When Croft calls it with arguments it has already
checked, the C name becomes a small entry point that checks the arguments
and calls a second version, and those Croft calls go straight to the
second version without checking again.

### Import
How a module brings in names another module exports: `import { Screen,
Controls } from snake`. An alias after `as` gives a name another name in the
importing module, in place of its own: `import { Controls as Keys } from
snake`. An alias can be in any case, and is used like the name itself:
`import { Parser as parser }` is called as `parser.count(text)`. A standard
module's built-in names take one too: after `import { pad_left as padded }
from std.text`, `text.padded(7, " ")` pads `text`, and `pad_left` is called
by the alias there, as any import is. Importing a
name the module doesn't export is an error. Imports can't go round in a
circle: since `platform` imports from `snake`, `snake` can't import from
`platform`, directly or through other modules, and the error names each
module on the way round. A module imports from the root module by the
package's name, and from a package's modules with the package's name in
front (see Package).

### Qualified name
A name written with its module in front, `snake.Position` or
`std.time.Date`. It needs no import, as long as the module exports the name.

### Module level
Declared directly in a module rather than inside a function or a struct.
Structs, enums, constants, functions, constraint functions, channels and
[module state](#module-state) live at module level, and nothing else holds
declarations.

## Syntax

The parts of a declaration, named on one function:

```croft
fn greet(): String & Length(0, 12) {
  "Hello, World"
}
```

`fn` is the keyword, `greet` the name, `()` the empty parameter list and
`String` the return type. Together they are the signature. `& Length(0, 12)`
constrains the result. The braces after it hold the body, here a code block
with one statement, the string literal `"Hello, World"`.

### Declaration
Something a program names and defines: a struct, enum, error, constant,
function, channel or module `let mut`. It starts with its
keyword, such as `fn`, `struct`, `error`, `signature` or `let`. Ports,
adapters, tasks and constraint functions are functions with a decorator above
them.

### Keyword
A word the language reserves, such as `fn`, `struct`, `let`, `mut`, `if` or
`match`. It can't be used as a name. Words such as `from`, `as` and
`channel` are only special in one place, so they stay ordinary names
elsewhere. `error` and `signature` are special only where a declaration
starts, as in `error Closed` or `signature Handler(request: Request): Response`,
so a parameter, a field or a `let` can be called `error` or `signature`. Words Croft has dropped, such as `where`, `each`, `with`, `value`,
`include` and `constraint`, are names again. A decorator's name, such as `port` or `io`, isn't a keyword.

### Comment
Text the compiler skips. A line comment runs from `//` to the end of the
line. A block comment runs from `/*` to the first `*/`, as in C, so block
comments don't nest. It can sit anywhere a space can, even in the middle of a
line, and one with a line break in it counts as a line break. Comments
directly above a declaration, with no blank line between, are its doc
comment, which the editor shows on hover. A comment at the end of a line of
code belongs to that line, so it's never a doc. A block comment written with a
column of stars, as in `/** ... */`, is shown without them.

### Signature
How code is called, written before its body: the keyword, the name, any
type parameters, the parameters and the return type, as in
`fn first_or<T>(items: List<T>, fallback: T): T`. A port is a function
written as its signature only.

A named signature is a signature given a name of its own, so it can be used
as a type. It's written as a `fn` line with the `signature` keyword in place
of `fn` and no body, and it's named in PascalCase, as types are:

```croft
signature Handler(request: Request): Response
```

Other decorators go on the lines above it, as they do on any declaration:
`@export` to share it with other modules, and `@io` for one whose functions
may reach ports. It lists its parameters even when it has none,
`signature Tick()`.

A parameter, a `let`, a list item, a constant, a struct's field or a variant's
field of that type holds a function, and calling it, `handler(request)`, runs
that function. Any function whose parameter types and result match fits,
whatever its parameters are called. So does a lambda, such as `request ->
text("Welcome aboard")`, and one that reads names from around it is a
closure.

A named signature is pure unless it's marked [`@io`](#io) too, as a
function is. A pure one holds only pure functions and lambdas, and any code
can call through it. An `@io` one holds pure and `@io` functions alike, and
a lambda given as one may call ports, but only `@io` code can call through
it:

```croft
@io
signature Handler(ctx: Context): Result<Body, HttpError>
```

Inside a task, a call through an `@io` one runs to its end without pausing
for now, so the other tasks wait while it does.

A function held this way can't be compared with `==` or sent over a
channel, so a struct or variant holding one can't go over a channel. An
error's field can't hold one either. Generic functions can't be held yet. The rule against calls that come back round still holds: a call
through a named signature counts as a call to each function the compiler can see it
reaching: what a constant, list or field of a struct was given anywhere, and
for a parameter, what each caller passes, counted as run by that caller. It
counts every function used as that named signature where it can't tell.

### Chain
A list of functions of one named signature, run one after another, where
each decides whether the rest run. The named signature's last parameter is
a `Next`, which names the named signature that ends the chain:
`signature Middleware(ctx: Context, next: Next<Handler>): Result<Body,
HttpError>`, with `signature Handler(ctx: Context): Result<Body,
HttpError>`. The chain's named signature takes the same parameters as its
end, then the `Next`, and gives back the same. Calling the `Next`,
`next(ctx)`, runs the rest of the chain and gives back what that gives: it
takes the end's parameters and gives back what the end does. A list of the
chain's functions runs with `run`, given the arguments and a value of the
end: `middleware.run(ctx, not_found)`. Any function can take a `Next<Handler>`
as its last parameter, whatever else it takes, to run the rest of a chain
it's passed. A `Next` is only valid while its chain runs, so it can only be
called, or passed straight on as the last argument to a function that takes
a `Next` with the same end. A chain calls back into the functions it runs,
but never deeper than its list is long, so the rule against calls that come
back round doesn't apply to `next`. The stack a chain needs is the frames of
the longest list it can run, or its list's `Length` times the largest of its
functions when the lists aren't known. A function that runs its own list
again is still caught.

### Closure
A lambda given as a value of a named signature that reads names from around
where it's written: `fn greeter(greeting: String): Greeting { name ->
greeting + ", " + name }`. What it reads is copied when the lambda is made,
and goes wherever the value goes, so a function can give one back. Croft's
values never change in place, so the copy reads as the original would, and
a closure can't read a `let mut`, in its function or in the module. It can't
read a `Next` or a channel, or a value that holds its own named
signature. A named signature that has a closure anywhere in the program
holds room for the largest one's copies in every value of it, which `croft
size` shows; one that has none is still just a pointer to a function.

### Parameter
One named input in a signature, with its type and any constraints:
`points: Int & Range(0, 999)`. A function with none still writes `()`.

A parameter's constraints can read the parameters before it in their
arguments, as `std.random`'s port does,
`fn between(low: Int, high: Int & AtLeast(low))`, or as
`width: Int & Range(1, COLUMNS - column)` does. They're checked while compiling
when the compiler knows the arguments, and otherwise when the call runs,
`or` included. They can't read a parameter that comes later, and `croft
check` says to put the one they read first.

A call gives its arguments by place, `add(2, 3)`, or names every one,
`add(b: 3, a: 2)`, in any order. It can't mix the two. A bare name counts as
named only in a call that names other arguments, where it stands for the
argument of that name: `place(column, row: 0)` means
`place(column: column, row: 0)`. On its own, as in `sail(ship)`, a bare name
is given by place. A struct literal or a copy takes a bare name anywhere (see
Struct). A constraint's arguments follow the same rule, and their names leave
out the value it checks: `Range(low: 0, high: 99)`.

### Type parameter
A single capital letter in angle brackets after a name, standing for a type
chosen at each use: the `T` in `first_or<T>`. See Generic.

### Return type
The type after the parameters and `:`, the kind of thing the body gives back.
With no return type it is `Unit`. A return type needs no `Length`, whether
the function is exported or not: what it gives back is as long as the
longest value its body can give (see Inferred size). A port's results are
the exception, since no body is in sight, so they say their `Length`.

### Type
What kind of thing a value is: `Int`, `String`, `List<Position>`, `Snake`. A
type can be followed by [`&`](#-attaching-constraints) and constraints
wherever it appears: on a field, parameter, return type, `let`, loop
counter, channel or constant, and inside angle brackets.

### Expression
Code that works out to a value: `1 + 2`, `game.score`, `"Hello, World"`,
a `match`, a call. In Croft nearly everything is an expression, `if` and
`loop` included. An expression, type or pattern can't nest more than 256
levels deep: each bracket, block, guard and sign counts a level, and so does
each operator, call or field in a chain. Deeper code is a `croft check` error.

### Literal
A value written out in full: `30`, `2.50`, `"Hit the wall"`, `true`, `[a, b]`, `[]`,
`["w": 1]`, `[:]`.

A string literal holds ASCII characters only, so its text is the same on
every machine. A character outside ASCII, such as `£` or `é`, is an error
that names it. A machine's own characters, such as the pound sign on an
Atari ST, are swapped in by its adapters, at the edge of the program.
Comments may hold any character.

### Interpolation
A value written into a string between braces: `"Hello, {name}"`. Any
expression can go between them, such as `{count + 1}` or `{head(snake).column}`,
as long as its value is a `String`, `Int`, `Float` or `Decimal`. A string can
run over several lines and take values on any of them, but each value has to
end on the line its `{` is on. `\{` writes a `{` itself, and a `}` on its own
is just text.

### Format codes
How a value in a string's braces is written, after a `:`: `"{energy:.9}"`
writes a `Float` with nine places after its point, `"{score:03}"` pads an
`Int` with zeros to three digits, and `"{name:>10}"` pads text to ten
characters. They're Python's and Rust's codes, written in the order fill and
alignment, sign, `0`, width, places, then `x`, `X` or `b` for hexadecimal or
binary. `format` takes the same codes, `energy.format(".9")`, written in the
call. The compiler checks them against the value's type and works out how
long the text can be from them.

### Statement
One step of a code block, on its own line: a `let`, an
[assignment](#assignment), or an expression.

### Block
Anything in braces. Each kind holds different things:

- A code block holds statements, run in order, and gives back the value of
  the last. A body, a guard and a loop each hold one:
  `if kept.contains(next) { Err(HitSelf { at: next }) }`.
- A field block holds the fields of a struct or an error:
  `struct Pair<A, B> { first: A, second: B }`.
- A field value block gives fields their values when making or copying
  one: `Position { column, row }`, `{ ..game, food: None }`. A copy starts
  with `..` straight after its `{`, which is how it's told apart from a code
  block.
- A variant block holds an enum's or an error's variants, and the enums or
  errors it takes in with `..`.
- A match block holds a `match`'s arms.
- A term block lists the terms a module imports:
  `import { Screen, Controls } from snake`.

Every block except a code block is a list, and so are brackets. Items on the
same line are separated by commas: `struct Pair<A, B> { first: A, second: B }`,
`Coins(count, extra) -> count + extra`. Inside braces a new line separates
them too, so a field block over several lines needs no commas, though a comma
at the end of a line is fine.

## Data

### Struct
A type defined by its fields, declared with `struct`:

```croft
struct Position {
  column: Int & Range(0, LAST_COLUMN)
  row: Int & Range(0, LAST_ROW)
}
```

A struct is a value: it's equal to another when their fields are equal, and
it's copied wherever it goes, so a function given one can't change the
caller's. It's made with its type name and braces,
`Position { column: 6, row: 2 }`, and a bare name there gives the field of
that name its value, so `Position { column, row }` means
`Position { column: column, row: row }`. A changed one is made as a
[copy](#copy). A way something can fail has a declaration of its own, an
[error](#error).

### Generic
A struct or function written once for many types, with type parameters that
are single capital letters: `struct Pair<A, B> { first: A, second: B }`,
`fn first_or<T>(items: List<T>, fallback: T): T`. Each use with different
types is an instance, such as `Pair<Int, String>` or `first_or<Position>`, which
the compiler makes and checks as if it had been written out by hand, so a
mistake in a template shows where it is used. A call's type parameters come
from what it is given, and from the type it must give back. A generic
function's body, and a generic struct's fields and constraints, use the names
of the module that declares it, wherever it's used; only the types for its
type parameters come from where it's used. Each instance is one type for the
whole program, so `Pair<Int, Int>` made in one module is the `Pair<Int, Int>`
another names.

### Single-value type
A struct around one value of another type, so it can't be mixed up with
other uses of that type: `struct Pence: Int & Range(0, 2_000_000)`. Made
with `Pence(1200)`, or a literal where a `Pence` is expected, and read with
`fare.value`. It has none of the operators of the type it holds, so
`Pence(fare.value * 2)` makes a new one, and its constraints are checked
there. `Line(text)` makes the same value as `Line { value: text }`: the
string goes straight into `value`, with the room its own `Length` gives it.

### Copy
A struct with some of its fields changed, written in braces with `..` and
the struct it copies first: `{ ..game, food: None }`. Every field not named
after it comes from `game`, which is left as it was. The `..` comes first
and only once, and naming a field twice is an error. A bare name gives the
field of that name its value, as it does when making a struct, so
`{ ..snake, heading }` means `{ ..snake, heading: heading }`. A copy is an
expression, so it can go anywhere a value can, as in `Ok({ ..game, snake })`.
Its fields change all at once, so the struct's constraints and invariants
are checked once, on the copy.

### Field
One named, typed part of a struct or an error:
`score: Int & Range(0, 999)`. A field's value is kept whole inside
the one holding it, in a list or option too, so a type can't hold itself,
directly or through other types: every type needs a known size. It holds
the other one's index into a list instead, such as `next: Option<Int>`.

A field that holds a string, `Bytes`, list, map or set says its `Length`,
since a struct can be made anywhere and the compiler can't see every value
it will hold. So does any type inside it that holds one, as in
`names: List<String & Length(0, 8)> & Length(0, 9)`. Snake's
`body: List<Position & OnGrid> & Length(1, MOST_CELLS)` is one. A field
without it is an error that says where the `Length` goes (see Capacity).

### Enum
A fixed set of named variants, which can carry data: `Held(days: Int)`.
A variant's field that holds a string, `Bytes`, list, map or set says its
`Length`, as a struct's field does: `Renamed(name: String & Length(1, 20))`.
Enums are for data. A way something can fail is an [error](#error), and only
an error can be a `Result`'s error type. An enum can take in the variants of
another enum by writing `..` and its name among its variants:

```croft
enum Direction { Up, Down, Left, Right }

enum Move {
  ..Direction
  Stay
}
```

The variants taken in are the enum's own, as if written there, so `match`
names them directly. An enum takes in only enums, as an error takes in only
errors. An enum can have up to 256 variants, counting the ones it takes in,
and `croft check` reports one that has more.

### Const
A named value fixed at compile time, in UPPER_SNAKE_CASE. It can take
constraints like a field: `const COLUMNS: Int & Range(4, 40) = 10`. Its value
is known when the program is compiled, so `croft check` reports one that breaks
them. A string, `Bytes` or list constant is as long as its value, and a
`Length` written on one is checked against it.

A target can give an exported `Int`, `Bool` or `String` constant a value of its
own in croft.toml, under `[target.<name>.constants]`: `COLUMNS = 32` for one of
the program's own, or `"air.screen.COLUMNS" = 32` for a package's. Constants
worked out from it follow, and `croft check` checks the program again with
each target's values.

### Constraint
A rule a value must keep, attached to its type with
[`&`](#-attaching-constraints). Besides the built-in `Range` and `Length`, a
constraint is a function with `@constraint` above it, a constraint function.
Its first parameter is the value being checked, it gives back a `Bool` that's
`true` when the value keeps the rule, and its body is pure:

```croft
@constraint
fn OnGrid(position: Position): Bool {
  position.column < COLUMNS && position.row < ROWS
}
```

It's used as `position: Position & OnGrid`, and only on a value of that
type. The arguments after `&` are its other parameters, so `AtLeast(low)` on
`high: Int & AtLeast(low)` checks `AtLeast(high, low)`. It's also a plain
function any body can call with all its arguments, as in `if
OnGrid(position) { ... }`. A constraint function is named in PascalCase, like
`Range` and `Length` beside it in types, while every other function is in
snake_case. It can't be `@io`, so it can't reach ports or module state, and
it can't be a port, an adapter, a task or `@extern` either. `@export` shares
it with other modules as usual. Without `or`, breaking one is a mistake by the caller: an error from
`croft check` when the compiler knows the value, and otherwise a stop while
the program runs. With `or`, which only a parameter's constraint can have,
breaking it fails the call with that error, which the caller handles like
any other failure: `column: Int & Range(0, LAST_COLUMN) or OffGrid { column }`.

### Range and Length
The built-in constraints. `Range(low, high)` limits a number. `Length(low, high)`
limits the item count of a list or the byte count of a string (UTF-8, so `é`
counts 2), and
`Length(n)` means exactly n. The compiler also uses them to decide memory size,
and a few places must have a `Length` for that reason (see Capacity).
A string, `Bytes`, list, map or set holds at most the target's `max_length`:
65535 on a Z80 or an Atari ST, and the largest `Int` on a desktop. A `Length`
that asks for more is an error on that target.

### Capacity
How much a string, `Bytes`, list, map or set can hold, fixed when the program
is compiled. Croft has no setting for it. Each value's room comes from a
`Length` written on it, or else from the values it can hold.

A `Length` is needed only where the compiler can't see where a value comes
from. Those places are the fields of a struct or an error, the fields of an
enum's or an error's variants, the parameters and results of a
[`@port`](#port), and a channel's messages. A value there that holds a
string, `Bytes`, list, map or set says its `Length`, and so does each item
type inside it that holds one. Snake's body says how many cells it can have:

```croft
struct Snake {
  body: List<Position & OnGrid> & Length(1, MOST_CELLS)
  heading: Direction
  growing: Int & Range(0, 9)
}
```

A table of the best scores would say it for the names and for the list that
holds them: `names: List<String & Length(0, 8)> & Length(0, 9)`. When one
is missing, `croft check` says which field or port it's on and shows where
the `Length` goes. Each of these places holds as many bytes or items as its
`Length` allows.

A generic struct's field of type `T` holds whatever its type argument is, so
an instance whose type argument holds a string, `Bytes`, list, map or set
says the `Length` on that type argument: with `struct Box<T> { item: T }`,
a box of text is a `Box<String & Length(0, 64)>`. A generic function given
one keeps the `Length`, so what it gives back needs none written again.

Everything else is as long as the longest value it can hold, which the
compiler works out (see Inferred size). That's every `let`, every
temporary, every constant, and what every function gives back, exported or
not. A parameter borrows what it's given, so it needs no `Length` either.
Any of them can still have a `Length` written by hand, which is checked like
any other constraint.

A string the program builds holds as many bytes as it can need: a literal
is as long as it is, `trim`, `slice` and each part of `split` or `lines`
are no longer than the string they come from, a joined string is as long as
both parts, one with values in braces as long as its text and those values,
`repeat` and `pad_left` as long as the `Range` of their count or width
allows, each item of the list `map` gives back has room for the longest
string its lambda can make, and a function gives back a string as long as
the longest it can return. Each part of `split` or `lines`, and the result
of `trim` or `slice`, borrows its characters from the string it comes from
rather than copying them, unless that string can change before the function
returns. A port the runtime fills, such as `std.console`'s `print`, takes a
string or `Bytes` of any length. So does one whose adapter only hands it to
native C with its length, as `std.files`'s `write` does, and so does a
constraint: it reads the value it checks where it is, at
whatever length that value has, and a `Length` on its own parameter is
checked like any other. A string too long for where it goes stops the
program and says which field it was.

`Bytes` are kept the same way: a literal holds as many values as it has,
`slice` and `set` no more than it came from, `add` one more, `add_u16` two
more, `+` as many as both, `to_bytes` as many as the string has
characters, and `std.files`'s `read(path, most)` as many as `most`. Lists
are kept the same way too: a literal holds as many items as it has,
`filter`, `map`, `drop`, `take`, `set`, `reverse`, `sort`, `sort_by` and
`unique` no more than the list they come from, `add` and `insert` one more,
`+` as many as both, `split` one more than its string has characters,
`lines` as many, `keys` and `values` as many as the map holds, and a set's
`items` as many as it holds.

A port's result can take its `Length` from one of its parameters, as
`std.files`'s `read(path: String, most: Int & Range(1, 65535)): Result<Bytes,
FileError> & Length(0, most)` does. It's kept in as much room as the most
any call asks for, so each call gives that parameter a number or a constant
the compiler can work out. A `let` in an adapter for that port can name the
same parameter in its `Length`, and it then gets as much room as the
result. That's how the bytes C reads wait while the adapter asks C how the
read went, before it gives back `Ok(data)` or an `Err`. C is given no more
room for them than `most`, so they can't be longer than their `Length`:

```croft
@adapter(std.files.read)
fn read(path: String, most: Int & Range(1, 65535)): Result<Bytes, FileError> & Length(0, most) {
  let data: Bytes & Length(0, most) = native croft_files_read(path.to_bytes(), path.length())
  let code: Int = native croft_files_failure()
  match code {
    0 -> Ok(data)
    _ -> Err(failure(code))
  }
}
```

A `let` like `data`, given back only as the result's value, is made in the
result itself, so its bytes are never copied. A `let` whose `Length` names
any other parameter, or a value only known while the program runs, is a
`croft check` error, since its room must be known when the program is
compiled.

A `let mut` is as long as the longest value it's ever given. Sometimes
nothing says how long that is, as for a string that a `loop` adds to on
each turn with nothing to stop it growing. Then the `let mut` needs a
`Length` of its own, and `croft check` says so:
`let mut trail: String & Length(0, 80) = ""`.

A list, map or set is sized from its values in the same way, and nothing
else: no setting or other list in the program gives it room. When nothing
says how many items it can get, as for one that `fold` builds up, or a map
that `set` adds to, it needs a `Length` of its own. It's written on the
`let`, the result or the field the value goes into, or on the `let mut` it's
given to again. A `Length` on some other value of the same type doesn't
count. Without one, `croft check` names the `let` or the result that keeps
it and shows where the `Length` goes: `let totals: Map<String, Int> &
Length(0, 100) = ...`. A value built up inside a longer line, such as
`scores.set("ann", 3).length()`, goes in a `let` with a `Length` first.

`croft size` lists these for each target. For strings, `Bytes` and each
type of list, Shared is how much that type's shared C struct holds, for a
value that needs just that much or a string the standard modules' C fills.
Own sizes lists the sizes every other value is kept in, each from its
`Length` or the values it holds.

A map or set with room for more than 32 entries also keeps a hash index
beside them, from 2 to 8 bytes for each entry it has room for, so finding a
key takes about as long however many it holds. A smaller one goes through
its keys in order, which is quicker at that size and needs no more memory.

### Inferred size
The capacity the compiler works out for a value that has no `Length` of its
own, from every value it can hold: a `let`, a temporary, a constant, or what
a function gives back, whether it's exported or not. A parameter has none of
its own, since it borrows what it's given. A `Length` written by hand always
wins. When the compiler can't work a size out, it asks for a `Length`.
A whole-number parameter with no `Range` gets the lowest and highest number
its calls pass, when every call's number is known to be inside a range, so
its arithmetic is worked out in 16 bits where that's enough. It's still an
`Int` to the program. Only the parameters of an `@extern` function, a
function used as a value, a task and a function taking a `Next` get none,
since some of their calls can't be seen.

### Size hint
A suggestion from `croft size` and the editor for a `Length` or `Range`
that would fit what a program actually holds, with the bytes it would save
on a target. A size hint never changes the program; you write the `Length`
yourself.

### `&` (attaching constraints)
Attaches constraints to a type, wherever a type is written: on a field,
parameter, return type, `let`, loop counter, channel or constant, as in
`score: Int & Range(0, 999)`. Several chain with more `&`s, and the value
must keep each of them: `Int & Range(0, 99) & Even`.

A type argument can have constraints of its own, inside the angle brackets,
and they apply to every item, key or value of that type, to the value
inside a `Some` or an `Ok`, and to each place a generic declaration uses its
type parameter:

```croft
struct Snake {
  body: List<Position & OnGrid> & Length(1, MOST_CELLS)
}
```

There, every cell of the body is on the grid, and the `&` after the `>` is
about the list itself. Maps and options work the same way:
`Map<String & Length(0, 64), Int & Range(0, 9)>`, `Option<Int & Range(1, 99)>`.
So `Pair<String & Length(0, 8), Int>` is an instance of its own. A
`Result`'s error type takes none, since each error is checked by its own
fields where it's made. A `Length` inside the brackets sizes those items, so
they take no more room than it allows.

On a parameter, a constraint can end with `or` and the error a broken one
fails the call with. The `or` belongs to the constraint just before it:
`column: Int & Range(0, LAST_COLUMN) or OffGrid { column } & Even`. So can a
constraint inside a parameter's type arguments: `doses: List<Int & Even or
OddDose>`. Only a parameter's constraints take `or`. A field's, a `let`'s, a
constant's and a result's must hold, so a broken one is a mistake. Between
two values, `&` is still the bit operator, as in `bits & 0x0F`.

### Invariant
A constraint on a struct as a whole, declared inside it. Making a struct
can't fail, so an invariant has no `or` and must hold, as a field's
constraints must: `invariant DayInMonth` on `std.time`'s `Date`. It is an error
from `croft check` when the compiler knows the value, and a stop while the
program runs otherwise.

### Error
A way that something can fail, declared with `error`. Only an error can be
a `Result`'s error type. An error has fields, or none, or variants, but never
both fields and variants:

```croft
@export
error HitWall { at: Position }

@export
error HitSelf { at: Position }

@export
error Crash { ..HitWall, ..HitSelf }

error Closed

error Overbooked { requested: Int }

error FerryError {
  Cancelled
  NoSailing(route: Route)
  ..Overbooked
}
```

An error with fields is made, read, copied and matched like a struct:
`Err(HitSelf { at: next })`, `hit.at`, `{ ..hit, at: next }` and
`HitSelf { at }` in a `match`. One with no fields is written by its name
alone, `Err(Closed)`. One with variants lists them as an enum does, plain or
with fields in brackets, and takes in other errors with `..`. What it takes
in is flattened into its own variants, so `?` passes any of them up and
`match` names them directly: `Err(HitWall { at })`, `Err(NoSailing(route))`.
An error takes in only errors, as an enum takes in only enums. Every error
in a program shares one numbering, so an error has no limit on its variants,
and an error's field can't hold a function. An error's fields, and its
variants' fields, say the `Length` of a string, `Bytes`, list, map or set
they hold, as a struct's fields do.

A module declares the errors of its functions and ports: Snake's `move`
fails with `HitWall` or `HitSelf`, taken in by `Crash`, and `std.files`
declares `NotFound`, `NoRoom` and `Unreadable`, and takes them into the
error `FileError` that its ports fail with. An error also follows `or`:
`next_to(from, snake.heading) or HitWall { at: from }`. An error says what
went wrong in the program's own terms. The message a person reads isn't part
of it, so `main` turns `HitWall` into "Hit the wall".

## Behaviour

### Function
Named code written with `fn`:
`fn next_to(position: Position, direction: Direction): Option<Position> { ... }`.
With no return type, a function gives back `Unit`. A function is
[pure](#pure-function) unless it has [`@io`](#io) above it. Calls in the
same module name it alone, `next_to(head, Direction.Up)`, and other modules
import it or write it with its module in front, as `snake.tile` names
`snake`'s `tile`. A function with no body is a [port](#port). A function
type with no body is a [named signature](#signature), written with
`signature` in place of `fn`.

### Pure function
A function without `@io`, which gives back the same result for the same
arguments and changes nothing outside itself. Every function is pure unless
it's marked otherwise. A pure function can't call a port, read or change
[module state](#module-state), use a channel or `spawn`, and nor can anything
it calls. Snake's `move`, `tick` and `steer_by` are pure: they work out a new
game from the old one, and only `main` and `draw` draw it. The compiler can run a pure
function while it compiles, when it knows the arguments, to check a
constraint on what it gives back.

### `@io`
Marks a function that reaches the world outside its arguments: it calls a
port, reads or changes [module state](#module-state), uses a channel or
`spawn`s a task, directly or through anything it calls. Snake's `draw` calls
the `clear`, `score` and `show` ports, so it's marked:

```croft
@io
fn draw(game: Game) {
  clear()
  score(game.score)
  show()
}
```

A function that does any of those without `@io` is an error naming the first
call on the way, such as "`draw` calls `clear`, a port, so it needs `@io`".
`main`, a target's `main`, every `@adapter` and every `@task` count as `@io`
without writing it. An `@io` function can call pure ones, but a pure one
can't call an `@io` one.

### Body
The code block in braces after a signature, whose last line is the result.
There's no `=` before it:

```croft
fn head(snake: Snake): Position {
  snake.body.first().unwrap_or(Position { column: 0, row: 0 })
}
```

A body is an expression with no `else`. A function with no body must have
`@port` above it, and a constraint function always has a body. A constant and a module `let mut` still take `=`, since what follows
them is a value rather than a body. No body calls itself, directly or through others: each call needs room on
the stack, so with no calls going round in a circle every program's stack has
a known size, and a loop does the same work. `croft check`, `croft compile`
and `croft run` fail when that size is over the target's `stack` in
croft.toml, 1 MiB unless it sets one. Any body can loop, so when the
compiler runs a pure function while it compiles, it gives up after a fixed
number of steps and leaves the check to run time.

### Let
Names a value: `let next = keys.first()`. A plain `let` never changes: it
can't be assigned to, and another `let` with the same name in the same body
is an error. Works in every body.

### `let mut`
A `let` that [assignments](#assignment) can change, in a body or at
[module level](#module-state). It keeps the constraints it was written with
whatever it's changed to, so `let mut total: Int & Range(0, 99) = 0`
stays in that `Range`. It's the function's own copy, as every value is, so
changing it never changes the value it was made from:

```croft
fn delayed(position: Position): Position {
  let mut moved = position
  moved.column = 0
  moved
}
```

### Module state
A `let mut` at module level, the one place a program keeps values between
calls. Any module can have one. It's given a value when the program starts,
and only `@io` functions and adapters can read or change it, since reading
it makes a function's result depend on more than its arguments. No `@task`,
and nothing a task calls, can reach it, so tasks never share it. It can't
be exported: another module changes it by calling an `@io` function in its
module. Snake's
`test` target plays a fixed route by keeping its keys there:

```croft
module scripted

import { Key } from snake

let mut keys: List<Key> & Length(0, 16) = [Key.Down, Key.Down, Key.Left]

@adapter(snake.pressed)
fn pressed(): Key {
  let next = keys.first().unwrap_or(Key.Quit)
  keys = keys.drop(1)
  next
}
```

### Assignment
Changes a `let mut`, or one field of one, on a line of its own:
`game = next`, or `moved.column = 0`, at any depth (`game.snake.heading =
Direction.Up`). It's a statement, never a value, so it can't sit inside an
expression. A field's constraints and the value's invariants are checked
again after each one. To change several fields at once and check them once,
assign a [copy](#copy): `game = { ..game, snake, food: None }`. List and string methods give back a changed
copy, and a list changes by assigning that copy back: `keys = keys.drop(1)`.

### List literal
`[a, b, c]` makes a list of exactly those items, and `[]` an empty one,
whose item type comes from where it is used.

### Loop
Repeats a block, in any function, pure or `@io`. `loop { ... }` runs until
`break`. A counted loop writes its counter's type and constraints, as a
`let` does: `loop (let row: Int & Range(0, 23)) { ... }` runs once for each
value the counter's constraints allow, in order. `Range` includes both ends,
so that loop runs 24 times. A loop gives back `Unit`, and `?` inside it leaves the whole function.
A `loop` with no counter and no `break` of its own never ends, so a line
after it is an error, and it can end a body with any result. A `break` in a
loop or lambda inside it ends only that one.

### Break
Ends the loop it is in. Written alone on its line, usually inside a guard.

### Spawn
Starts a [`@task`](#task) function as a task of its own and carries on
without waiting for it: `spawn answer(request)`. Any `@io` function can
spawn, and spawning makes a function `@io`. `spawn` only takes a call to a
`@task` function, though that function can also be called the usual way.
The task gets its own copy of every argument, strings and `Bytes` included.
A task can't outlive the function that spawned it: when that function
reaches its end, it waits there until all of its tasks have finished. A task
can't spawn tasks of its own, so neither a `@task` function nor anything it
calls may use `spawn`.

### Task
A function with `@task` above it, and a run of it started by `spawn`,
running beside the function that started it and any other tasks. A `@task`
function gives back `Unit`, since nothing waits for a result, so it handles
its own errors. It counts as `@io` without writing it, but it can't reach
[module state](#module-state), and nor can anything it calls: tasks share
nothing and talk through channels. Tasks take turns: a task pauses just
before each port call, in its own function or in any function it calls, and
the next task gets a turn. Pure functions never pause, since they can't call
ports. A check that fails inside a task, such as a value too long for its place,
ends only that task: its message is printed and its slot is freed, while the other tasks carry on.
Adapters let go of what the task was using: `std.socket_server` answers 500 if
nothing was sent yet and closes the task's connection, and `std.stdio_files`
closes its open files. A connection the task was given but never read from
isn't the task's yet, so `std.socket_server` closes it once the request timeout
has passed without any task reading from it. Once it finishes, a program in which a task failed
exits with status 1.

### Task slot
Room for one task. Each target has a fixed number of them, set with `tasks`
in `croft.toml`, or 16 when it doesn't say. Every slot is as big as the
largest `@task` function any `spawn` starts, including the functions it calls
that can pause, so the program never allocates memory for a task. When
every slot is in use, `spawn` gives the running tasks turns until one of
them finishes.

### Scheduler
The C that gives tasks their turns. It's written into a program only when
the program uses `spawn` or a channel. Today's scheduler runs on one core
and gives each task that's due a turn one, in the order they became due. When
a task's own port call has to wait on a socket, such as a connection with
nothing to read yet, the task gives up its turn and the others run until the
socket is ready, when it joins the end of the tasks due a turn. Tasks
waiting on sockets or for a time cost a turn nothing, however many there are. This needs the adapter's
native C to wait through the scheduler. An adapter that doesn't holds up
every task while it waits.

### Channel
A queue of messages, the values that tasks pass to each other, declared in a
module with the type of message in brackets after `Channel`, and how many
messages it holds at once after it: `channel orders: Channel<Order> &
Length(0, 8)`. A message is kept whole in the channel, and the compiler
can't see which task sent it. So a message that holds a string, `Bytes`,
list, map or set says its `Length` inside the brackets, as a struct's field
does: `channel lines: Channel<String & Length(0, 32)> & Length(0, 8)`. A
`send` given a longer message stops the program and says which rule it
broke, unless `croft check` already saw it.
Its name is lowercase, and
`@export` lets other modules use it. Using a channel makes a function `@io`.
`orders.send(order)` adds a message at the back, and
`orders.receive()` takes the message at the front as an `Option`. When the
channel is full, `send` waits until a task takes a message out. When it's
empty, `receive` waits until a task sends one, and gives back `None` once
no task is left that could. A `send` that would wait with no task left
that could make room stops the program.

### Message
A value sent through a channel. Each task that receives one gets its own
copy, so tasks still share nothing.

### Guard
An `if` without `else`. When its condition holds and its block gives back a
value, that value is returned and the body ends. A block that only takes
steps (an assignment, `break`, a port call) runs them and the body carries on.
Every body ends with an unconditional line.

### Match
Chooses by enum variant, error, struct or whole number and must handle every value. A last
arm of `_` handles everything the arms above it don't: `_ -> 0`. Inside a variant's
brackets, a plain name binds that field, and a pattern matches only what it
names, at any depth: `Err(NotFound) -> 2` handles one error, and
`Some(Ok(Coins(count)))` one variant inside two others. Arms are tried in
order, so a later `Err(other)` handles the errors left. Anything in front of a
variant names the type matched there, written any way that type can be:
`Coin.Copper` or `shop.Coin.Copper`, but not `Purse.Copper`.

An error is matched as it's made. One with fields takes a struct's pattern,
`Err(Overbooked { requested })`, one with none is named alone,
`Err(Closed)`, and the variants of an error, its own and those it takes in,
are named directly with their fields in brackets: `Err(NoSailing(route))`.

A struct's pattern is written as the struct is made, with its fields in
braces in any order: `HitWall { at }` binds `at`, and `HitWall { at: spot }`
binds it to `spot`. A field can hold a pattern of its own, such as a number,
and then matches only that: `Position { column: 0, row }`. Without `..` every
field must be named. With `..` at the end, the fields it doesn't name are
skipped: `HitWall { at: Position { row: 0, .. } }`. The struct's name alone,
as in `Err(HitWall)`, binds nothing.

A whole number, written as
anywhere else (`0`, `-1`, `0x4F`, `1_000`), matches an `Int`, on its own or
inside brackets as in `Some(0)`. A match on an `Int` ends with `_`, unless the
`Int` has a `Range` of at most 256 numbers and each of them has an arm. A call
has the `Range` on its function's or port's result, and a plain `let`
has the `Range` of what it's given, as well as its own. A
remainder `x % k` counts as having the `Range` 0 to `k - 1` when `x` is never
below 0 (its `Range` starts at 0 or above, or it's a `length()`) and `k` is a
number above 0 known as the program is compiled, so `match frame % 4` needs
arms for 0 to 3 and no `_`. Inside brackets, a name that binds the field
handles the numbers left as well.

### `?` and `or`
How failure is handled. `?` passes a failure up when the body's error is
the same, or takes it in with `..`. An error that declares variants of its
own beside the ones it takes in, as `FerryError` does with `Cancelled`, only
passes up through an error that takes in `FerryError`. One without them, such
as `Crash`, passes up wherever every error it takes in does. `or` fails with a more specific error instead:
`next_to(from, snake.heading) or HitWall { at: from }`. `or` works on a
`Result`, on an `Option` (failing when it is `None`) and on a `Bool` check.
A `Result` that is neither passed up nor the body's result doesn't compile.

On a parameter's constraint, `or` names the error a broken one fails the
call with, `requested: Int & Range(1, 250) or Overbooked { requested }`
(see [`&`](#-attaching-constraints)). Only parameters take it.

### Result
What a body that can fail gives back: `Result<Snake, Crash>`. A body
whose last line is a plain value counts as success, so an `@io` function
returning `Result<Unit, Crash>` can end with a port call. Its error side
must be an [error](#error), which says what went wrong. Structs and enums
are for data, so they can't go there.

### Built-ins
Functions and methods every program has, with no import. Functions: `Some`,
`None`, `Ok`, `Err`, the constraints `Range` and `Length`, and `debug` and
`debug_stop` (see Debug). Strings:
`length`, `is_empty`, and joining with `+`. Numbers: `to_string`, `to_float`
on an `Int`, and `round` and `floor` on a `Float`, which give an `Int`. Lists:
`length`, `is_empty`, `first`, `last`, `contains`, `get`, `index_of`, `add`,
`drop`, `take`, `reverse`, `filter`, `map`, `all`, `any`, `count`, `find`,
`sum`, `min_by`, `max_by`, `sort_by`, `sort` for numbers and strings,
`unique`, `insert`, `set`, which changes the item at a place, `fold`, whose lambda takes the total and each item
(`(total, item) -> total + item`), `split`, which gives the items between
those its lambda gives back `true` for as one list each, empty ones included, and joining with `+`. Options: `is_some`, `is_none`, `map`, `unwrap_or`.
Results: `is_ok`, `is_err`, `map`, `map_err`, `unwrap_or`. Every method is
called with brackets, even one that takes nothing: `names.length()`,
`found.is_none()`, `stock.keys()`. Only fields are read without them, such as
`fare.value` or a struct's own fields.

### Map
Keys, each with a value, imported with `import { Map } from std.collections`:
`let moves: Map<String, Int> = ["w": 1, "s": 2]`, or `[:]` when empty.
`get` gives an `Option` of a key's value, `set` and `remove` give a changed
copy, and `contains`, `length`, `is_empty`, `keys` and `values` read it.
`keys` and `values` come out in the order the keys were added: setting a key it already has keeps its place, and
removing one moves the keys after it down one place. Two maps are equal when
they hold the same keys with the same values, in any order. A map has room
for as many entries as its `Length` allows, or, where it needs none, as many
as the values it can hold (see Capacity).

### Set type
Items of one type, each held once, imported with `import { Set } from
std.collections`: `let seen: Set<Int> = [3, 1]`, or `[]` when empty, where a
set is expected. `add` and `remove` give a changed copy, and `contains`,
`length`, `is_empty` and `items`, a list in the order they were added, read
it. Two sets are equal when they hold the same items, in any order. A set
has room for as many items as its `Length` allows, or, where it needs none,
as many as the values it can hold (see Capacity).

### Bytes
A sequence of bytes, each from 0 to 255, for file contents, saves and network
messages. Written as a list of numbers where `Bytes` is expected:
`let header: Bytes = [0x44, 0x4E, 1]`. It has `length`, `is_empty`, `get`
(an `Option<Int>`), `set`, `add` and `slice`, and joins with `+`:
`header + [0, 1]`. `get_u16` and `add_u16` read and write a number from 0 to
65535 in two bytes, the low byte first, as the Z80 and 6502 keep them;
`get_u16_be` and `add_u16_be` put the high byte first, as the 68000 does. `std.text` turns text into bytes with
`to_bytes`, and back with `to_text`; `std.encoding` writes them as hex or
base64 and reads them back, and gives their CRC-16 or CRC-32. Each `Bytes` is kept in the most values
it can need, as a string is; see Capacity.

### Open file

A file a program opened with `std.files`'s `open(path)`, to read it in parts
without opening it again for each one. `open` gives back a `File`, each
`read_from(file, length)` gives back the next part of up to `length`
bytes, and none once the file has ended, and `close(file)` lets it go.
A `File` that's been closed reads nothing: `read_from` fails with
`Unreadable`, even if another file has been opened since. `std.stdio_files`
keeps as many files open as there are task slots, or `FOPEN_MAX` in a
program without tasks, and `open` fails with `NoRoom` once they're all in
use, so a file left open uses one up until the program ends.

### Standard module
A module of built-ins a program imports before using, like any other module:
`import { trim, split } from std.text`. `std.text` has `contains`,
`starts_with`, `ends_with`, `index_of`, `to_upper`, `to_lower`, `trim`,
`slice`, `split`, `lines`, `replace`, `repeat`, `pad_left`, `pad_right`,
`code_at`, `to_int`, `to_decimal` and `to_bytes` for strings, `to_hex` for
whole numbers, `from_code` and `from_hex`, `join` for a list of strings, and
`to_text` for bytes. `std.numbers`
has `Decimal`, `max`, `min`, `abs`, `clamp`, `pow`, `sign`, `sqrt`,
`checked_add`, `checked_subtract` and `checked_multiply`, and the
constraint functions `AtLeast(low)` and `AtMost(high)`, which keep a number at
or above `low` and at or below `high`. `std.collections` has `Map` and `Set`.
`std.console` has the ports for printing, reading lines, arguments, the
environment and exiting (see Console).
A standard name can also be written in full, with its module in front,
`std.collections.Map<String, Int>`, `std.numbers.Decimal<2>` or
`std.time.Date`, and then needs no import, as `snake.Position` needs none.
`std.encoding` has `to_hex`, `to_base64`, `crc16` and `crc32` for bytes,
`from_hex` and `from_base64`, which make bytes from text, and
`percent_encode` and `percent_decode` for strings. `to_hex` is a method, so
the value it is called on picks the module; `from_hex` means what the
module imports it from, and a module can't import it from both.
Each file of a module sees what any of them imports.

Some standard modules are written in Croft and join the program when it
imports from them or writes one of their names in full, such as
`std.files.FileError.NotFound` or `std.time.days_between`.
Each port of a standard module is a function with `@port` above it,
imported like any other function. A target fills each one with the standard
adapter for its [machine](#machine) unless a line of its adapters table in
`croft.toml` names another (see Adapter).
`std.files` has the ports `read`,
`read_part`, which reads up to a length from an offset, `size`, `write`,
`append`, `exists`, `remove`, `list`, which gives the names in a folder in
byte order, each folder's ending in `/`, `make_folder`, which makes each
folder on the way, `copy`, for a file of any size, `rename`, and `open`,
`read_from` and `close`, for an open file, its errors `NotFound`, `NoRoom` and
`Unreadable`, and the error `FileError` that takes them in. The adapter
module `std.stdio_files` fills them with C's stdio on every machine. It keeps
the files it has open in its C, so a target takes every `std.files` port from
it or none, and `std.files."*" = "recorded.*"` swaps them all for a module of
the program's own. Its
`list` and `make_folder` need POSIX, so they fail with `Unreadable` on
machines without it. It fails with `NotFound` only when nothing is at the
path, or a file is written, appended to, copied or renamed into a folder
that isn't there, and with `Unreadable` for a file that is there but can't be opened,
which `exists` still finds; a machine whose C has no POSIX `ENOENT` can't
tell the two apart and fails with `NotFound`. It never cuts a path short:
one longer than 255 bytes, or with a NUL byte in it, fails with `Unreadable`.
Its `write` writes the whole file beside it
first, under the same name with its last character changed to `~` (`!` for
a name that already ends in `~`), then rename that over the file, so a write
that fails part way leaves the old file as it was. On a POSIX machine it
fails with `Unreadable` when a file is already at that name, and leaves it
alone; it writes the file a symbolic link points to, keeping the link, and
the new file keeps the old one's permissions.
`std.http` has the ports `get`, `post`, `put` and `delete`. Each
takes a URL of up to 1024 characters and a map of up to 8 headers to send,
`[:]` for none, and `post` and `put` take a body after them. Each gives a
`Response` (its `status`, its `headers` as a map with names in
lower case, leaving out a name longer than 64 characters or a value longer than
`HEADER_LENGTH`, and joining the values of a
header that comes more than once with `, `, its `cookies`, each `set-cookie`
value on its own in the order they came, up to 8, and its `body`) or an
`HttpError`:
`Unreachable`, `TimedOut` or `TooLarge`, which means the body is longer than
`BODY_LENGTH` bytes. The adapter module `std.curl_http` uses libcurl,
which also handles HTTPS. It fills them on a target built for the machine
Croft runs on, and only a program that calls one of them is linked with
`-lcurl`. No standard adapter fills them on other machines, so a target for
one that calls them names an adapter of the program's own.
It follows at most 10 redirects (301, 302, 303, 307 and 308) and gives the
last answer's status, headers, cookies and body. A 303 turns any request into a `get`
and a 301 or 302 turns a `post` into one, each leaving the body behind; 307 and
308 keep the method and the body. It speaks only http and https, redirects included: any other URL,
such as `file:///etc/passwd`, and an eleventh redirect fail with `Unreachable`.
`std.http` also has ports for answering requests rather than
making them. `listen(port_number)` starts listening on every network
interface, or fails with `PortInUse` or `CantListen`. `accept()` waits
for the next connection and gives it back as a `Connection`, or `None` when
the server isn't listening. A program spawns a task for each connection, and
the task calls `read(connection)` for each request on it, which gives
back a `Request` (its `connection`, `method`, `path`, `query`, `headers` with
names in lower case, and `body`), or `None` once the connection has closed.
A request's body holds up to `REQUEST_BODY_LENGTH` bytes, 64 unless the
target raises it with `"std.http.REQUEST_BODY_LENGTH" = 512` under
`[target.<name>.constants]`. The adapter answers a longer one with 413, and
the program never sees it. `BODY_LENGTH` is only about a `Response`'s body.
`respond(request, response)` answers it with a `Response`, whose
status must be from 100 to 599. A body too large to hold at once goes in
parts: `begin(request, response, length)` sends the status, headers
and cookies with a body of `length` bytes, `response.body` being the first
part, and each `send(request, part)` sends the next. Other tasks get
a turn between parts, and a task's frame only holds one part. A connection
stays open for the next request unless the client asks to close it, or a
streamed body ends up longer or shorter than its `length`. A file is sent
whole with `send_file(request, response, path)`, which sends
`response`'s status, headers and cookies, then the file as the body,
without its bytes passing through the program. It fails with `NoFile` when
there's no file at `path` the program may read, and with `NotAFile` for a
folder or anything else that isn't a file, before anything is sent, so the
program can answer some other way. `std.socket_server` sends the file with the
machine's `sendfile` where it has one. The adapter answers a request
that's broken with 400, one too large for its fields with 413 and one
that's too slow with 408, then closes the connection, so Croft code never
sees it. Before it closes, it reads and throws away what the client still
sends, for up to half a second and 256 KB, since closing with part of the
request unread would reset the connection and the client could lose the
answer. The adapter module `std.socket_server` uses POSIX sockets, and fills these
ports on a target built for the machine Croft runs on. It keeps its
connections in its C, so a target takes all of these ports from it or none. How long a client
gets to send a request, to send the next one on an open connection and to
take a response are set in `croft.toml` with `request_timeout`,
`idle_timeout` and `send_timeout`, in seconds, under the target's `server`
table. They're 30, 60 and 30 when it doesn't say. A `Response`'s body holds
up to `BODY_LENGTH` bytes, a constant of `std.http` that the target's
`body_length` sets under the same table, 16384 when it doesn't say. A body
larger than it goes out in parts with `begin` and `send`, or straight from
a file with `send_file`. `croft check` checks a body it can work out against
16384. In the same way, a `Request`'s `path` holds up to `PATH_LENGTH`
characters and its `query` up to `QUERY_LENGTH`, which the target's
`path_length` and `query_length` set, 1024 each when it doesn't say. A
request with a longer path or query gets 414 from the adapter. A server
that only needs short URLs can lower them, so each request takes less
memory. Every header map in `std.http`, on a `Request`, on a `Response` and
in the client's requests, holds names of up to 64 characters and values of
up to `HEADER_LENGTH`, which the target's `header_length` sets under the
same table, 256 when it doesn't say. The adapter leaves out a request's
header that's longer, and a `Response` with one fails its check. A server uses more than one core when its target sets `processes`
under the same table, such as `processes = 8`, or `processes = "cores"` for
one on each core: `listen` opens the port, then starts that many
worker processes, which each carry on from there with their own tasks and
memory, sharing nothing. Tasks the program spawned before `listen` run in
every worker. The process that started them stays in `listen` and only
looks after them: when a worker ends because of a signal, such as a crash
or being killed, it starts another in its place, and when it's told to stop,
it stops them all. Linux spreads connections between the workers with
`SO_REUSEPORT`, and other machines let them take turns at one listening
socket. Without the setting, a server runs in one process. A `Connection`
holds a count of how often its place has been used, as an `Open file` does,
so one that's been closed never reaches the next connection in its place.
A header whose name or value holds a carriage return, a line feed or a NUL,
which could slip another header in, or whose name is empty or holds a colon,
fails the request with `Unreachable` before anything is sent. The headers go
only to the origin the program named: once a redirect leads to another
scheme, host or port, none of them are sent again.
`std.random` has the port
`fn between(low: Int, high: Int & AtLeast(low)): Int`, a whole number
from `low` to `high` with both ends included, and two adapter modules fill
it. `std.seeded_random`, the default on a machine other than the one Croft
runs on or WASI, is a xorshift32 generator, seeded
from C's `time` and the process id the first time it's used, so it's no good
for anything secret. `std.system_random`, the default on the machine Croft runs on
and on WASI, reads the operating system's own random
numbers (`arc4random_buf`, `getrandom`, WASI's `random_get` or `/dev/urandom`)
and stops the program when there are none to read. A target takes the other
with a line such as `std.random.between = "std.seeded_random.between"`. `low` above `high` breaks
the constraint on `between`'s `high`, `std.numbers`'s `AtLeast(low)`.
`std.time` has the structs `Date`, a `year` from 1 to 9999, `month` and `day`
on the Gregorian calendar, only ever a day its month has, so 30 February and
29 February 2025 are no date, and `Time`, an `hour`, `minute` and `second` on a
24-hour clock, the ports `today`, `now`, `wait` and `elapsed`,
and the functions
`days_between` and `add_days`, which count leap years. It exports the
rules behind `Date` too, the constraint function `DayInMonth` and the function
`is_leap_year`, for a program's own constraints. The adapter module
`std.system_clock` fills its ports with C's `time` and `localtime` on
every machine. A machine with no clock
gives 1 January 1970 at midnight.
`wait(milliseconds)` waits before carrying on. A task gives up its
turn while it waits, so the other tasks run, and anywhere else the whole
program waits. `elapsed()` gives the milliseconds since the program
first used the clock, on a steady clock that changes to the time of day
don't move. It's for measuring how long something took, and it starts
again from 0 after about 24 days.

## The outside world

### Port
What a program needs from the outside world: a function with `@port` above
it and no body, which an [adapter](#adapter) fills on each target. Snake's
`snake` module declares the ports it draws with and reads keys from:

```croft
@export
@port
fn tile(column: Int & Range(0, 39), row: Int & Range(0, 23), tile: Tile)

@export
@port
fn pressed(): Key
```

It's called like any other function, `tile(column, row, Tile.Head)`, and
only from `@io` code. A port's parameters borrow what they're given, as any
function's do, so a parameter needs no `Length`: `std.console`'s
`print(text: String)` takes a string of any length. A `Length` written on
one is checked like any other constraint, as `over` does for its message:

```croft
@export
@port
fn over(message: String & Length(0, 40), points: Int & Range(0, 999))
```

A port's result is made by the adapter on the other side, out of the
compiler's sight, so a result that holds a string, `Bytes`, list, map or set
says its `Length`. A string C gives back is copied into that much room and
cut there. So does each item inside a parameter, such as the
strings in `names: List<String & Length(0, 8)>`, since the adapter may keep
them. A list a port gives back keeps the room its own `Length` gives, and
doesn't make any other list larger.

 A port's parameter constraints, such as
`std.random`'s `high: Int & AtLeast(low)`, are kept by each caller,
whatever adapter fills it. A port
needs `@export` before an adapter in another module can fill it. Every port
a target reaches needs a line in the target's adapters table naming its
adapter, unless it's a standard port, which has a default. When one has
none, `croft check` names the port and the target, and gives the line to add.

### Console
The ports in `std.console` that print and read lines, imported like any
other: `import { print } from std.console`, then `print("hello")` in an
`@io` function. `write` and `write_bytes` write text and bytes without a new
line, `print_error` prints to the error output, and `read_line()` gives an
`Option<String>`, None at the end of the input. Every target has built-in
adapters for them, so a target's adapters table needs no line for them. A
line fills one with an adapter of the program's own instead, as a test
target's can to keep what's printed: `std.console.print = "recorded.print"`.

### Arguments
The port in `std.console` that gives a program its command-line arguments:
`arguments()` gives a `List<String>`. Targets without a command line, such
as the ZX Spectrum, give an empty list. An argument longer than the port's
`Length` allows, or more arguments than its list holds, stops the program
rather than being cut short.

### Environment
The port in `std.console` that reads the program's environment variables:
`environment_variable("HOME")` gives an `Option<String>`, None when the variable
isn't set. Every target fills it, through C's `getenv`; targets without
environment variables give None. A value longer than the port's `Length`
allows stops the program rather than being cut short.

### Process
The port in `std.console` for the running program: `exit(code)` stops it at
once with an exit code from 0 to 255. Every target fills it, through C's
`exit`.

### Adapter
A function with `@adapter` above it that fills a port on the targets whose
adapters table names it. The decorator names the port, and the function matches it:
the same parameter types and the same result, as a function must to fit a
named signature. It can leave the constraints out, and then it keeps the
port's. If it writes them, they're the port's, in any order, and every name
in them is one its own module can see. Adapters usually sit in a module of
their own, such as Snake's `text_screen`, which draws with native C:

```croft
module text_screen

import { Tile } from snake

@adapter(snake.tile, native: "terminal.c")
fn tile(column: Int & Range(0, 39), row: Int & Range(0, 23), tile: Tile) {
  native text_tile(column, row, tile)
}
```

An adapter that calls a [native](#native) names the C file that holds it
after its port, with `native:`, and the C libraries that file calls with
`libraries:`, in either order. Each takes a string or a list of strings:
`@adapter(engine.screen_clear, native: ["../platform/desktop.c",
"../platform/desktop_croft.c"], libraries: ["sdl3"])`. A path is read from
the folder of the adapter's own `.croft` file, and must stay inside the
project, or inside the package for a package's adapter. A file that isn't
there is a `croft check` error at its string. A helper file that the
adapter's C calls goes in the same list. A target builds the C of the
adapters it takes, each file once however many adapters name it, and links
their libraries once each, so a Spectrum target never sees a desktop's SDL
files. Every `.h` in the folder of a C file it builds is copied beside it,
so headers need no line, and `program.c` includes each one that declares a
native the program calls. So a desktop header that includes `<SDL.h>` can
sit beside a Spectrum's C without stopping the Spectrum's build. A header
beside the C declares the natives the adapter calls (see Native).

An adapter names its assembly files with `assembly:` the same way, such as
`@adapter(screen.draw_map, native: "c64.c", assembly: ["c64_cells.s",
"c64_map.s"])`, and can name only `assembly:`. Each file ends in `.s`, `.S`
or `.asm`, with the paths and names `native:` takes, and none can share its
name without the ending with a C file the target builds, since both would
build to one object file. A `.c` in `assembly:` is an error that says to put
it in `native:`, and a `.s` in `native:` one that says to put it in
`assembly:`. A target copies the assembly of the adapters it takes beside
its C, and `croft run` and `croft size` hand it to the target's `cc`, which
assembles it. Every `.h` and `.inc` beside an assembly file is copied as a
header beside C is, and a header there can declare a native the assembly
defines. Croft doesn't read the assembly.

An adapter's body calls C with plain values and makes the port's result
from what C gives back. C can't give back a `Result` or an `Option`, so an
adapter that fills one asks C how it went and makes it in Croft:

```croft
@adapter(std.files.open)
fn open(path: String): Result<File, FileError> {
  let id: Int = native croft_files_open(path.to_bytes(), path.length())
  if id < 0 {
    Err(failure(native croft_files_failure()))
  }
  Ok(File { id: id })
}
```

An adapter whose body is one `native` call, passing numbers, flags, enums,
records and literal strings and giving back no string or `Bytes`, is
written in C where its port is called, so it costs no function of its own.
When some call leaves it something to check, such as a column that may be
past its `Range`, its function is kept for that call, and then every call
calls the function rather than writing the `native` call again.

An adapter counts as `@io` without writing it, and keeps anything it needs
between calls in [module state](#module-state). Each target says which
adapter fills each port in its adapters table in `croft.toml`, so Snake's
`desktop` target reads keys with the `keyboard_controls` module and its `test`
target plays a fixed route with the `scripted_controls` module:

```toml
[target.desktop.adapters]
snake.pressed = "keyboard_controls.pressed"

[target.test.adapters]
snake.pressed = "scripted_controls.pressed"
```

A line names the port in full, as a dotted key, and the adapter function in
full, and the adapter's `@adapter(...)` must name that port. The last part of
a key can hold one `*`, in quotes as TOML needs, which stands for any text in
the names of that module's ports, and the adapter's last part holds one too,
standing for the same text: `engine."screen_*" = "engine.desktop_screen_*"`.
A line naming one port wins over a line with a `*`. A standard port needs no
line, since the standard adapter for the target's machine fills it, and a
line in the table fills it with another. A module of adapters with module
state, or a standard one whose C keeps state, fills all of its ports on a
target or none, since its adapters share that state.

C for one machine goes on an adapter of its own, which that machine's
target takes. A target's old `native` and `libraries` settings, and the old
`[adapter.<name>]` tables, are errors that show the decorator to write.

### Starting value
What a field holds when it is left out, written after its type and
constraints: `lives: Int & Range(0, 9) = 3`. Any struct may give its fields
one. An enum variant's fields have none, since they are given
like arguments. A module `let mut` always has a value, which it holds when
the program starts: `let mut numbers: List<Int> & Length(0, 8) = [3, 4,
0, 0, 8, 5]`.

### Native
Calls a C function by its own name: `native text_tile(column, row, tile)`.
Only allowed inside `@adapter` functions, so every call to C goes through a
port. The C function is plain C, declared in a header beside the C file the
adapter names, which Croft copies beside the program and `program.c`
includes after `program.h` when it declares a native the program calls. Snake's `terminal.h` declares the natives its
adapters call:

```c
void text_tile(int column, int row, int tile);
void text_over(const char *message, int points);
int keyboard_key(void);
```

What C sees for each Croft type:

| Croft type | A parameter in C | A result in C |
|---|---|---|
| `Unit` | (none) | `void` |
| `Bool` | `int` | `int`, and any number but 0 is `true` |
| `Int` | a whole number, in the header's type | a whole number |
| `Float` | `double` | `double` |
| plain enum | its variant's number, 0 for the first | its variant's number |
| `String` | `const char *`, ended with a NUL | `const char *`, copied into the result |
| `Bytes` | `const unsigned char *` | `unsigned char *out, long room` as the last two parameters, giving back how many it wrote |
| a record, list, map or set | `const T *` to `program.h`'s type | `T *out` as the last parameter |

C converts each number to the type its header gives the parameter, so one
header serves every target, whatever `Range` a target's constants give a
number. A plain enum's numbers each have a `#define` in `program.h`, such as
`snake_Tile_Head`.

A string literal is passed as it's written, and so is one a port call
passes, as in `write("\n")`, when the adapter only hands that parameter
whole to C and leaves nothing to check: C is called where the port is,
with no copy. Any other string is copied into
room for its most length and a NUL, and the most length comes from a
`Length` on the port's parameter, `message: String & Length(0, 40)`. A
string whose most length the compiler can't tell is a `croft check` error
saying where to write one. A Croft string can hold a NUL, which ends a C
string early, so a native that must see every byte takes
`path.to_bytes(), path.length()` instead, as `std.files`'s natives do. `Bytes`
come as their first byte, and the adapter passes how many there are itself:
`native shelf_sum(data, data.length())`. A string C gives back is copied up
to the `Length` of the place it goes, and cut there: the port's result, or a
`let`, an argument, a field, `Some`, `Ok` or a list item with a `Length` of
its own, as in `let line: String & Length(0, 120) = native read_line()`. A
NULL pointer gives the empty string. C gives back `Bytes` by writing up to
`room` of them at `out`, and `room` is that place's `Length` too.
A record C writes at `out`, on its own or in a list, set or map, is checked
against its fields' constraints once C has written it, as any value from
outside the program is, so C that breaks a field's `Range` stops the
program with that field's message.
A plain enum C gives back, on its own or as a field of a record it writes,
is checked to be one of the enum's variants, so C that gives back 9 for a
`Light` of four variants stops the program with a message that names the
adapter and the enum, such as ``light: `native lamp_light` gave back a
number that isn't a `Light` ``.

A native no header beside the adapter's C declares is a `croft check` error
that names the headers Croft looked in and shows a declaration to paste. So
is one declared the way natives were written before Croft 0.20, with
`croft_unit *out` or `croft_string_view`, and the error shows the plain
declaration. A `Result` or an `Option` straight from `native` is an error
too, since C gives back a plain value and the adapter's body makes the
`Result`.

A native keeps its own name in C, so Croft's C names for the program keep
clear of what the user's C declares. When one of them, such as the C name
`screen_setup` of the adapter `setup` in module `screen`, is also a native
the program calls or a name a header `program.c` includes declares (a
function, variable, type, macro or enum constant), Croft gives its own
another, `croft_own_screen_setup`. Only an [`@extern`](#extern) function
keeps its C name whatever a header declares.

`program.h` defines `CROFT_USES_` and the native's name, such as
`CROFT_USES_text_tile`, for each one the program still calls once unused
functions are left out. Native C can wrap a native in `#ifdef` with it, so
programs that never call it don't carry its code. Native C includes
`program.h` when it needs Croft's types, such as a record's struct. The C
that defines a native is in a file the adapter names with `native:` or `assembly:`, which a
target builds when it takes that adapter.

A target that builds assembly also gets `croft_uses.inc` beside its C,
setting `CROFT_USES_` and the native's name to 1 for each native the program
calls, in the syntax of the assembler its `cc` runs: `CROFT_USES_x = 1` for
ca65 (`cl65`), `.set CROFT_USES_x, 1` for gas (gcc, clang, cross-compilers
such as `m68k-atari-mint-gcc`, or no `cc`), and `DEFC CROFT_USES_x = 1` for
z80asm (`zcc`). An assembly file includes it and wraps a routine in
`.ifdef` or `IFDEF`. A `cc` Croft can't tell the assembler of gets no uses
file.

### Source file
A file of Croft code, ending in `.croft`, or in `.cro` on machines whose file
names are limited to 8.3. Either is read in capitals too, as in `SNAKE.CRO`.

### Project
A folder of source files compiled together as one program, with a `croft.toml`
when it needs more than the default. The program is every module in those
files, with the packages and standard modules they reach, and it starts at
the target's [main](#main). A folder inside it that has its own
`croft.toml` is a project of its own, so its files are left out, as Cargo
leaves out a package kept inside another.

### Package
A project whose modules another program uses. The program lists it in
`[dependencies]` in its project file, by a folder (`tariffs = { path =
"../tariffs" }`) or by a git repository and a version tag (`git = "...",
version = "0.1.0"`, fetched at `v0.1.0` into a cache every project shares),
and imports its root module by the package's name, `import { rate } from
tariffs`, and its other modules with the package's name in front:
`import { duty } from tariffs.customs`. Inside the package, its modules name
each other without it, and import its root module by the package's name.
Only the modules the program reaches are read, and the package's targets are
left out. Its adapters name their C in their decorators, read from the
package's own files, so a program builds the C an adapter needs only on
targets that take it. A package's C is copied with the package's name in
front, `tariffs_rates.c`, so two packages can each have a `rates.c`, unless
the file's name starts with it already. A header named that way, such as
`tariffs_rates.h`, is included by one name whether the package is built
alone or by a program. A package can list packages of its own. The program gets one version of each,
the highest of the lowest versions asked for.

### Lock file
`croft.lock`, beside the project file, written by Croft: for each package
fetched with git, the commit its tag pointed at and a hash of its files. It's
committed with the project, so every machine builds the same files, and a tag
moved since is refused.

### Debug
`debug(value)` writes a value to standard error and gives it back, so it can
go around any expression: its file, line and expression, then the value as
it would be written in Croft, each part on a line of its own when it doesn't
fit in 80 characters. Like Rust's `dbg!`. `debug_stop` writes the value the
same way and stops the program with exit code 1, like Laravel's `dd`. A
target that sets `debug = false` can't be built while the program calls
either one, and `croft check` reports the call for each such target.

### Short code
What a failed check prints on a target that sets `error_short_codes = true`:
`E12 tile` in place of `tile: column must satisfy Range(0,
39)`, so the messages don't take room on a small machine. The build
writes every message the program can stop with, by its code, to `errors.txt`
beside the C. Codes are numbered in the order the messages come in the C, so
they can change when the program does.

### Project file
`croft.toml`, beside the source files. Like Rust's `Cargo.toml`, it holds what
is about the build rather than the program's code: the program's name, and
for each target the adapter that fills each port (a
`[target.test.adapters]` table with lines such as `snake.pressed =
"scripted_controls.pressed"`), the folders that hold the C libraries its
adapters link (`include_folders` and `library_folders`), the
number of task slots (`tasks`), the server's timeouts
(`[target.desktop.server]`), and, only when it starts somewhere other than
the root module's `main`, the function it starts at (`main = "checks.run"`).
The old `adapters = [...]` list of modules is an error that shows the table
to write instead. The C a target builds comes from the adapters it takes
(see Adapter), so a target's old `native` and `libraries` settings and the
old `[adapter.<name>]` tables are errors that show the `@adapter(...)` line
to write. Sizes aren't set there: the old `strings_length`
and `bytes_length` settings are errors that say to write a `Length` where
one is needed (see Capacity). A project without a croft.toml runs its root
module's `main` on `desktop`.

### Machine
What a target builds for, named by its `machine` setting (`machine =
"spectrum"`). C that only one machine needs goes on an adapter of its own,
such as `spectrum_screen.clear` with `native: "spectrum.c"`, and that
machine's target takes it in its adapters table. The kind of
machine its `cc` builds for picks the standard adapters that fill standard
ports by default: the machine Croft runs on, WASI, or any other.

### Main
Where a program starts: the function `main` in the [root module](#root-module).

```croft
// The program starts here.
fn main() {
  let mut game = new_game()
  draw(game)
}
```

It takes no parameters, and counts as `@io` without writing it. It doesn't
need `@export`, since it's where the program starts rather than a caller. It
gives back `Unit`, or a `Result` whose error it can pass up with `?`; the
program then prints the error's name on standard error and stops with exit
code 1. A target can start somewhere else by naming a function, with its
module in front, under `main` in `croft.toml`: `main = "checks.run"`. That
function counts as `@io` too. Building or running a program with no `main`
in its root module, for a target that names none, is an error.
`croft check` doesn't need one.

### Target
A machine to build for, such as `spectrum_48k`, `atari_st`, `desktop` or `test`.

### Check
Reading, parsing and checking a project, and the rules each of its targets
sets, such as its `stack`, without writing or building any C (`croft check`).

### Compile
Checking a project, generating code and building it (`croft compile`).

### Diagnostic
An error the compiler reports, with its file, line and column.
