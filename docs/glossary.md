# Glossary

The shared language for Croft. These terms mean the same thing in the language,
the compiler's code, error messages and conversation. If a new concept needs a
name, add it here first.

Examples come from Logistics, a small cargo shipping system after the one in
Eric Evans' *Domain-Driven Design*. It is the test fixture in
`tests/fixtures/logistics`.

## Structure

### Context
A bounded context: a named boundary inside which every term has one meaning.
Everything in Croft is declared inside a context. It's written in braces or
with a [header line](#header-line), and can be split across files.

### Header line
A line at the top of a file, such as `service Booking`, that declares a
context, service, aggregate or adapter without braces. Everything below it
belongs to it, to the end of the file. A context's header line comes first;
a service's, aggregate's or adapter's comes after it, one per file. Each can
be split across files by starting each file with the same header lines.
Ports, repositories, values and the rest are always braced. It's not a C
header file, such as the `program.h` Croft writes.

### Export
The braced list of terms a context lets other contexts import:
`export { Edge, Path }`. A service has one too, listing the operations other
services may call: `export { set_up, route }`. Either can go anywhere among
the declarations or operations, and `croft fmt` moves it to the top, where
it goes by convention. Anything a context or a service doesn't export is private to it, and
one with no `export` exports nothing. Another context reaches an operation
only when its context exports the service and the service exports the
operation. A context or a service may list `export` more than once, in one
file or in each file's part, and the lists join; a name can only be exported once. Aggregates are never exported, nor anything inside
them but their events, nor their repositories, nor anything whose fields or
signature hold one. Other contexts know an aggregate by its identity, its
errors through an enum its own context exports:
`enum ShippingError { include Cargo.Error }`, and work on it by calling a
service its context exports.

### Import
How a context brings in terms another context exports: `import { Edge, Path } from Routing`.
An alias after `as` gives a term another name in the importing context, in
place of its own: `import { Edge as Link } from Routing`. An alias can be in
any case, and is used like the term's own name: `import { Parser as parser }`
is called as `parser.count(text)`.

### Context level
Declared directly inside a context rather than inside an aggregate. Values,
enums, errors, constants, constraints, identities, functions, translations,
policies, services, ports, adapters and repositories live at context level.

## Syntax

The parts of a declaration, named on one function:

```croft
fn greet(): String where Length(0, 11) = {
  "Hello, World"
}
```

`fn` is the keyword, `greet` the name, `()` the empty parameter list and
`String` the return type. Together they are the signature. `where Length(0, 11)`
constrains the result, so it is part of the contract. Everything after `=` is
the body, here a code block holding one statement, the string literal
`"Hello, World"`.

### Declaration
Something a program names and defines: a context, value, enum, constant,
constraint, identity, entity, aggregate, function, factory, command, policy,
service, port, repository, adapter, translation or the domain. It starts with
its keyword, such as `fn`, `value` or `aggregate`.

### Keyword
A word the language reserves, such as `fn`, `let`, `if`, `match` or `where`.
It can't be used as a name. Words such as `on`, `for`, `from` and `when` are
only special in one place, so they stay ordinary names elsewhere.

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
How code is called, written before its contract: the keyword, the name, any
type parameters, the parameters and the return type, as in
`fn first_or<T>(items: List<T>, fallback: T): T`. A port declares its
operations by signature only.

A named signature is a signature given a name of its own by a `signature`
declaration, with no body, so it can be used as a type: `signature Handler(request: Request): Response`.
A parameter, a `let`, a list item, a constant, a value's field or a variant's
field of that type holds a function, and calling it, `handler(request)`, runs
that function. Any function whose parameter types and result match fits,
whatever its parameters are called. So does a lambda, such as `request ->
text("Welcome aboard")`, and one that reads names from around it is a
closure. A named signature has no contract lines of its own: they belong to
each function that fits it.

Where a named signature is written decides what it holds, as it does for
`fn`. One written in a context, outside any service, is pure: it holds plain
functions and lambdas, which can't call ports or services, and anything can
call through it. One written in a service is for operations, and is named
like them, `Kernel.Handler`, and exported in the service's `export`. It can
call the ports its service calls, or fewer, listed in its own contract block
as an operation's are: `signature Handler(ctx: Context): Result<Body,
HttpError> { calls { Console } }`. It holds operations of any service, plain
functions and lambdas. A lambda given as one is checked as an operation that
calls the signature's ports, so it can call services too. An operation of the
same service fits when it calls no port the signature doesn't list; an
operation of another service fits whatever ports it calls, as calling another
service never adds its ports to the caller's. Only an operation or the domain
can call through a named signature written in a service. Inside a task, a call
through one runs to its end without pausing for now, so the other tasks wait
while it does.

A function held this way can't be compared with `==`, saved or sent over a
channel, so a value or variant holding one can't be a field of an entity, an
aggregate, an event or an error, and can't go over a channel. Generic functions can't be
held yet. The rule against calls that come back round still holds: a call
through a named signature counts as a call to each function the compiler can see it
reaching: what a constant, list or field of a value was given anywhere, and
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
where it's written: `fn greeter(greeting: String): Greeting = name ->
greeting + ", " + name`. What it reads is copied when the lambda is made,
and goes wherever the value goes, so a function can give one back. Croft's
values never change in place, so the copy reads as the original would, and
a closure can't read a name that a `set` changes. It can't read a `Next`, a
port, a repository or a channel, or a value that holds its own named
signature. A named signature that has a closure anywhere in the program
holds room for the largest one's copies in every value of it, which `croft
size` shows; one that has none is still just a pointer to a function.

### Parameter
One named input in a signature, with its type and any constraints:
`deadline: Int where Range(0, 3650)`. A function with none still writes `()`.

A call gives its arguments by place, `add(2, 3)`, or names every one,
`add(b: 3, a: 2)`, in any order. It can't mix the two. Factories and commands
always name their arguments, since they're the domain's own sentences:
`issue Steer(heading: 90) on voyage`. A constraint's arguments follow the same
rule, and their names leave out the value it checks: `Range(low: 0, high: 99)`.

### Type parameter
A single capital letter in angle brackets after a name, standing for a type
chosen at each use: the `T` in `first_or<T>`. See Generic.

### Return type
The type after the parameters and `:`, the kind of thing the body gives back.
With no return type it is `Unit`.

### Type
What kind of thing a value is: `Int`, `String`, `List<Leg>`, `Cargo`. A
type can be followed by `where` and constraints wherever it appears on a
field, parameter, return type, `let` or constant.

### Expression
Code that works out to a value: `1 + 2`, `cargo.route`, `"Hello, World"`,
a `match`, a call. In Croft nearly everything is an expression, `if` and
`loop` included. An expression, type or pattern can't nest more than 256
levels deep: each bracket, block, guard and sign counts a level, and so does
each operator, call or field in a chain. Deeper code is a `croft check` error.

### Literal
A value written out in full: `30`, `2.50`, `"CNHKG"`, `true`, `[a, b]`, `[]`,
`["CNHKG": 4]`, `[:]`.

### Interpolation
A value written into a string between braces: `"Hello, {name}"`. Any
expression can go between them, such as `{count + 1}` or `{fee_for(cargo)}`,
as long as its value is a `String`, `Int`, `Float` or `Decimal`. A string can
run over several lines and take values on any of them, but each value has to
end on the line its `{` is on. `\{` writes a `{` itself, and a `}` on its own
is just text.

### Format codes
How a value in a string's braces is written, after a `:`: `"{energy:.9}"`
writes a `Float` with nine places after its point, `"{bay:03}"` pads an
`Int` with zeros to three digits, and `"{name:>10}"` pads text to ten
characters. They're Python's and Rust's codes, written in the order fill and
alignment, sign, `0`, width, places, then `x`, `X` or `b` for hexadecimal or
binary. `format` takes the same codes, `energy.format(".9")`, written in the
call. The compiler checks them against the value's type and works out how
long the text can be from them.

### Statement
One step of a code block, on its own line: a `let`, a `set`, or an
expression.

### Block
Anything in braces. Each kind holds different things:

- A code block holds statements, run in order, and gives back the value of
  the last. A body, a guard and a loop each hold one:
  `if hit_points == 0 { Defeated }`.
- A contract block sits between a signature and `=`, and holds
  constraints, on parameters or on lines of their own, and `calls`. See
  Contract block.
- A field block holds the fields of a value, entity, aggregate, error or
  event: `value Pair<A, B> { first: A, second: B }`.
- A field value block gives fields their values when making or copying
  one: `Cargo { ... }`, `route with { destination: "NLRTM" }`.
- A variant block holds an enum's variants.
- A match block holds a `match`'s arms.
- A declaration block holds the declarations inside a context, aggregate,
  service, port, repository or adapter.
- A term block lists the terms a context exports or imports:
  `import { Edge, Path } from Routing`.
- The contexts block is the domain's context map.

Every block except a code block is a list, and so are brackets. Items on the
same line are separated by commas: `value Pair<A, B> { first: A, second: B }`,
`Coins(count, extra) -> count + extra`. Inside braces a new line separates
them too, so a field block over several lines needs no commas, though a comma
at the end of a line is fine.

## Data

### Value
A value object: defined only by its fields, equal when its fields are equal,
and never changed. Made with its type name, `RouteSpecification { origin: "CNHKG", destination: "FIHEL", arrival_deadline: 30 }`.

### Generic
A value or function written once for many types, with type parameters that
are single capital letters: `value Pair<A, B> { first: A, second: B }`,
`fn first_or<T>(items: List<T>, fallback: T): T`. Each use with different
types is an instance, such as `Pair<Int, String>` or `first_or<TrackingId>`, which
the compiler makes and checks as if it had been written out by hand, so a
mistake in a template shows where it is used. A call's type parameters come
from what it is given, and from the type it must give back. A generic
function's body, and a generic value's fields and constraints, use the names
of the context that declares it, wherever it's used; only the types for its
type parameters come from where it's used. Each instance is one type for the
whole program, so `Pair<Int, Int>` made in one context is the `Pair<Int, Int>`
another names.

### Single-value type
A value around one value of another type, so it can't be mixed up with
other uses of that type: `value Day: Int where Range(0, 3650)`. Made
with `Day(30)`, or a literal where a `Day` is expected, and read with
`day.value`. It has none of the operators of the type it holds, so
`Day(day.value + 1)` makes a new one, and its constraints are checked
there.

### With
Makes a changed copy of a value: `route with { destination: "NLRTM" }`. The original
is untouched. An aggregate is only copied this way inside its own commands and
factories; elsewhere it changes by issuing a command.

### Field
One named, typed part of a value, entity, aggregate or error:
`arrives: Int where Range(0, MAX_DAY)`. A field's value is kept whole inside
the one holding it, in a list or option too, so a type can't hold itself,
directly or through other types: every type needs a known size. It holds an
id of the other one instead, such as `List<TrackingId>`, or, for a value with
no identity, its index into a list, such as `next: Option<Int>`.

### Enum
A fixed set of named variants, which can carry data: `Held(days: Int)`. An
enum can have up to 256 variants, counting the ones it includes, and
`croft check` reports one that has more. An enum of errors doesn't have this
limit.

### Const
A named value fixed at compile time, in UPPER_SNAKE_CASE. It can take
constraints like a field: `const MAX_LEGS: Int where Range(1, 9) = 3`. Its value
is known when the program is compiled, so `croft check` reports one that breaks
them. A `Length` on a string, `Bytes` or list constant also says how much room
it's kept in. Without one, it's kept in the target's `strings_length` or
`bytes_length`, or 16 items for a list, and `croft check` reports a value
that's longer.

A target can give an exported `Int`, `Bool` or `String` constant a value of its
own in croft.toml, under `[target.<name>.constants]`: `COLUMNS = 32` for one of
the program's own, or `"Air.Screen.COLUMNS" = 32` for a package's. Constants
worked out from it follow, and `croft check` checks the program again with
each target's values.

### Identity
A distinct type whose only job is to tell entities apart. A `TrackingId` can
never be used where a `HandlingEventId` is expected. Each names what it
identifies, `identity TrackingId for Cargo: Int`, and that aggregate or entity
holds it in one field. An identity comes from a whole-number literal, a port,
or code in its own context that makes one built on `Int` from a number:
`TrackingId(number)`, checked against its constraints. Any context reads that
number with `.value`.

### Entity
Something with an identity that stays the same while its other fields change.
Entities only exist inside the aggregate that owns them.

### Aggregate
The consistency boundary around one or more entities and values. It owns its
entities, invariants, errors, events, factories and commands. It is only made
by its own factories and only changed by its own commands. It can be
written with a [header line](#header-line).

## Constraints and invariants

### Constraint
A rule a value must keep. A named one is a pure check that returns `Bool`,
whose first parameter is the value being checked: `constraint Overdose(mg:
Int, max: Int) = mg <= max`, used as `mg: Int where Overdose(4000)`. It can
only be used on a value of that type, or an identity built on it. A
contract line such as `from != to` is a constraint without a name. Without
`or`, breaking one is a mistake by the caller: an error from `croft check`
when the compiler knows the value, and otherwise a stop while the program
runs. With `or`, which only a
parameter's constraint or a contract line can have, breaking it fails the
call with that error, which the caller handles like any other failure:
`mg where Overdose(4000) or Overdosed`.

### Range and Length
The built-in constraints. `Range(low, high)` limits a number. `Length(low, high)`
limits the item count of a list or the byte count of a string (UTF-8, so `é`
counts 2), and
`Length(n)` means exactly n. The compiler also uses them to decide memory size.
A string, `Bytes`, list, map or set holds at most the target's `max_length`:
65535 on a Z80 or an Atari ST, and the largest `Int` on a desktop. A `Length`
that asks for more is an error on that target.

### Capacity
How much a string, list or `Bytes` can hold, fixed when the program is
compiled. A string field, variant field, parameter, result or `let` that `set`
changes with a `Length` constraint holds that many characters. A string the program builds holds as
many as it can need: a literal is as long as it is, `trim`, `slice` and each
part of `split` or `lines` are no longer than the string they come from, a
joined string is as long as both parts, one with values in braces as long
as its text and those values, `repeat` and `pad_left` as long as
the `Range` of their count or width allows, each item of the list `map`
gives back has room for the longest string its lambda can make, and a function gives back a
string as long as the longest it can return, and no longer than its result's
`Length`, or the target's `strings_length` when it has none, unless every
call to it is in sight (see Inferred size). Each part of `split` or
`lines`, and the result of `trim` or `slice`, borrows its characters from the string it comes from rather than
copying them, unless that string can change before the function returns. A
string with nothing to bound it, such as a field, holds the target's
`strings_length`, 32 unless croft.toml sets it, whatever `Length`s the rest
of the program has, and a parameter borrows what it is given, up to its
`Length` or that size. A `let` that `set` changes, and the result and parameters
of a function or operation that isn't exported, are kept in their inferred size instead. An
operation the runtime or native C supplies, such as `Console.print` or
`Files.write`, takes a string or `Bytes` of any length, and so does a
constraint: it reads the value it checks where it is, at whatever length that
value has, and a `Length` on its own parameter is checked like any other. A string too long for where it
goes stops the program and says which field it was. `Bytes` are kept the same way: a field, variant field,
parameter, result or `let` that `set` changes with a `Length` holds that many values, a literal holds
as many as it has, `slice` and `set` no more than it came from, `add` one
more, `add_u16` two more, `+` as many as both, and
`to_bytes` as many as the string has characters, and `Files.read(path, most)`
as many as `most`. A `Bytes` with nothing to bound it holds the target's
`bytes_length`, 64 unless croft.toml sets it, whatever `Length`s the rest of
the program has; a longer one going into it stops the program. Lists are kept the same way: a field, variant field, parameter,
result or `let` that `set` changes with a `Length` holds that many items, a literal holds as many as it
has, `filter`, `map`, `drop`, `take`, `remove`, `set`, `reverse`, `sort` and
`unique` no more than the list they come from, `add` and `insert` one more, `+` as many as both, `split`
one more than its string has characters, `lines` as many, each no more than a list of strings with
nothing to bound it (more parts than that stop the program), and `keys` and
`values` as many as the map holds, and a set's `items` as many as it holds. A list with nothing to bound it holds the
longest `Length` on any list of the same items, or 16 if none has one. A
`let` list, set or map that `set` changes must say its `Length`, as in
`let items: List<Int> where Length(0, 200) = []`, since nothing else says
how much it can grow. A map or set with room for more than 32 entries also
keeps a hash index beside them, from 2 to 8 bytes for each entry it has room
for, so finding a key takes about as long however many it holds; a smaller
one goes through its keys in order, which is quicker at that size and needs
no more memory. The index is never saved.

### Inferred size
The capacity the compiler works out for a `let`, a temporary, or the result
or a parameter of a function or operation that isn't exported, from every value it can hold, when it has no
`Length` of its own. A `Length` written by hand always wins.

### Size hint
A suggestion from `croft size` and the editor for a `Length`, `Range` or
setting that would fit what a program actually holds, with the bytes it would
save on a target. A size hint never changes the program; you write the
`Length` yourself.

### Where
Attaches constraints to a type, on a field, parameter, return type, `let` or
constant:
`deadline: Int where Range(0, 3650)`.
A type argument can have one constraint of its own, inside the angle
brackets: `List<String where Length(0, 8)>`, `Option<Int where Range(1, 99)>`
or `Map<String where Length(0, 64), String where Length(0, 256)>`. It applies
to every item, key or value of that type, to the value inside a `Some` or
an `Ok`, and to each place a generic declaration uses its type parameter, so
`Pair<String where Length(0, 8), Int>` is an instance of its own. A
`Result`'s error type takes none, since each error is checked by its own
fields where it's made. A `Length` there sizes those items, so they take no
more room than it allows. Only one constraint fits inside the brackets,
since a comma there starts the next type argument: a list can add more with
`each`, and any type can use a constraint of its own that checks several
things.

### Each
Applies a constraint to every item in a list: `where Length(0, MAX_LEGS), each GoesSomewhere`.
`each Length(0, 8)` sizes the items as well, the same as writing
`List<String where Length(0, 8)>`.

### Invariant
A constraint on a value or an aggregate as a whole, declared inside it. An
aggregate's names the error it fails with and is checked after every factory
and command: `invariant ClaimedAtDestination or ClaimedElsewhere`. Making a
value can't fail, so a value's has no `or` and must hold, as a field's
constraints must: `invariant DayInMonth` on Std.Time's `Date`. It is an error
from `croft check` when the compiler knows the value, a stop while the
program runs otherwise, and checked whenever Storage reads one back.

### Error
A named way that something can fail, optionally with fields:
`error NoSuchCargo { tracking_id: TrackingId }`. An aggregate declares the
errors its commands and factories fail with. A context can declare errors too,
for its functions, services and ports: `Std.Files` declares `NotFound`,
`NoRoom` and `Unreadable`, and gathers them in the enum `FileError` that its
`Files` port fails with. Errors are part of the domain;
messages shown to the customer are not. A field can hold another error, an
error set or an enum of errors, `error Refused { why: Cargo.Error }`, but only
directly, never inside a list, option or value, and never the error itself.

### Contract
What a piece of code needs and what it promises, written before its body:
the constraints on its parameters, after each type or in its contract block
(`deadline where Range(0, 3650)`, or a line of its own such as `from != to`),
and, for a service's operations, `calls`; the `where` constraints on its
result; and, for an aggregate, its invariants. A contract states domain
rules once, where they apply, names
failures in the ubiquitous language, keeps bodies simple, and tells the
compiler how much memory data needs.

### Contract block
The braces between a signature and `=`, holding the parts of a contract
that don't go in the signature: constraints on parameters, contract lines
such as `from != to`, and `calls`. It's left out when there's nothing to say.

```croft
fn unload(weight_kg: Int, to: UnLocode, from: UnLocode): Int {
  weight_kg where Range(1, 5000)
  from != to
} = weight_kg
```

A service's own `calls` are the default contract for its operations: one that lists its own `calls` in its contract
block can only narrow them. The domain's contract block holds the context
map, its imports and its `calls`.

## Behaviour

### Factory
The only way to make a new aggregate. Declared inside it, with an optional
contract block and a body that gives back the aggregate:
`factory Book(tracking_id: TrackingId, route: RouteSpecification) = Cargo { ... }`.
Called from the aggregate's own context with named arguments,
`Cargo.Book(tracking_id: SAMPLE_CARGO, route: route)?`, it gives back a `Result`
with the aggregate's errors. The new aggregate must meet its invariants. An
aggregate with no errors and no invariants can't fail, so its factories give
back the aggregate itself, and a `?` after one is an error, as it is after any
value that isn't a `Result`.

### Command
The only way to change an aggregate. Declared inside it, with an optional
contract block and a body.

### Issue
Sends a command to one aggregate: `issue AssignToRoute(...) on cargo` for a value
you hold, or `issue RecordHandling(...) on Cargo(event.tracking_id)` to load,
change and save by identity. Arguments are always named. On a value you hold
it gives back the changed aggregate in a `Result` with the aggregate's errors,
or, when the aggregate has no errors and no invariants, the aggregate itself.
By identity it always gives back a `Result`, since loading and saving can fail.

### Event
Something that happened, named in the past tense, declared inside the
aggregate that raises it. Raised in a command body with `emit`. An event
only counts once its aggregate is saved: if the changed aggregate is never
saved, its events are dropped, so policies never react to a change that was
not kept.

### Policy
A reaction to an event that issues a command, often in another aggregate or
context: `policy UpdateDelivery when HandlingEvent.Registered = { ... }`.

### Function
A pure calculation that doesn't belong to one value or aggregate:
`fn satisfies(itinerary: Itinerary, route: RouteSpecification): Bool = ...`. With no return
type, a function or operation gives back `Unit`.

### Service
The outer layer, where the program meets the world: a named group of
operations, `service Booking { fn set_up() = ... }`. A service holds no
state of its own. It lists the operations other services may call in its
`export` (see Export). It may list `calls`, the default contract for its
operations: one that lists no `calls` of its own gets these, and one that
does may only narrow them in its contract block. A service may list `calls`
more than once, and the lists join. Its `export` and `calls` can go anywhere
among its operations; `croft fmt` puts `export` first, then `calls`, then
the operations.
It can be written with a [header line](#header-line). When it's split
across files, each file's `calls` apply only to the operations in that file.

### Operation
What a service does, written with `fn` inside it: it lists the ports it
uses in `calls` in its contract block, loads aggregates, issues commands and
calls ports. Called with its service in front, `Booking.route(SAMPLE_CARGO)?`, from another
service's operation or the domain; an operation names the others in its own
service without it. One its service doesn't export can only be called by
the other operations of its own service. An operation that calls another in its
own service lists every port that one calls. Ports, adapters and
repositories have operations too, written the same way.

### Body
Everything after `=`: one expression, or a code block. Bodies are expressions with no `else`.
No body calls itself, directly or through others: each call needs room on
the stack, so with no calls going round in a circle every program's stack has
a known size, and a loop does the same work. `croft check`, `croft compile`
and `croft run` fail when that size is over the target's `stack` in
croft.toml, 1 MiB unless it sets one. Domain bodies (commands,
functions, constraints, translations) have no loops, so they always finish;
list methods such as `map` and `sum` do their iterating.

### Let
Names a value that never changes. Works in every body.

### List literal
`[a, b, c]` makes a list of exactly those items, and `[]` an empty one,
whose item type comes from where it is used.

### Set statement
Changes an aggregate's field in a command, an adapter's field, or a
service's own `let` name. Not allowed anywhere else. A `let` name keeps the
constraints its `let` wrote whatever `set` changes it to.

### Loop
Repeats a block, in services and adapters only. `loop { ... }` runs until
`break`. `loop (let i where Range(0, 99)) { ... }` runs once for each value the
counter's constraints allow, in order; `Range` includes both ends, so that loop runs
100 times. A loop gives back `Unit`, and `?` inside it leaves the whole service.

### Break
Ends the loop it is in. Written alone on its line, usually inside a guard.

### Spawn
Starts a service operation as a task of its own and carries on without
waiting for it: `spawn answer(request)`. Like `loop`, it's only allowed in
services. The operation it starts must give back `Unit`, since nothing waits
for a result, so the task handles its own errors. The task gets its own copy
of every argument, strings and `Bytes` included. A task can't outlive the
operation that spawned it: when that operation reaches its end, it waits
there until all of its tasks have finished. A task can't spawn tasks of its
own, so neither the operation `spawn` starts nor any operation it calls may
use `spawn`.

### Task
An operation started by `spawn`, running beside the operation that started
it and any other tasks. Tasks take turns: a task pauses just before each
port call, in its own operation or in any operation it calls, and the next
task gets a turn. Plain functions never pause, since they can't call ports.
A check that fails inside a task, such as a value too long for its place,
ends only that task: its message is printed, the events it raised in that
turn are dropped, and its slot is freed, while the other tasks carry on.
Adapters let go of what the task was using: `SocketServer` answers 500 if
nothing was sent yet and closes the task's connection, and `StdioFiles`
closes its open files. A connection the task was given but never read from
isn't the task's yet, so `SocketServer` closes it once the request timeout
has passed without any task reading from it. Once it finishes, a program in which a task failed
exits with status 1.

### Task slot
Room for one task. Each target has a fixed number of them, set with `tasks`
in `croft.toml`, or 16 when it doesn't say. Every slot is as big as the
largest operation any `spawn` starts, including the operations it calls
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
context with the type of message it holds and how many it holds at once:
`channel Orders: Order where Length(0, 8)`. A service lists it in `calls`
like a port. `Orders.send(order)` adds a message at the back, and
`Orders.receive()` takes the message at the front as an `Option`. When the
channel is full, `send` waits until a task takes a message out. When it's
empty, `receive` waits until a task sends one, and gives back `None` once
no task is left that could. A `send` that would wait with no task left
that could make room stops the program.

### Message
A value sent through a channel. Each task that receives one gets its own
copy, so tasks still share nothing. A message isn't an event: events are
raised by aggregates for policies, and they never go through a channel.

### Guard
An `if` without `else`. When its condition holds and its block gives back a
value, that value is returned and the body ends. A block that only takes
steps (`set`, `emit`, `break`, a port call) runs them and the body carries on.
Every body ends with an unconditional line.

### Match
Chooses by enum variant or whole number and must handle every value. A last
arm of `_` handles everything the arms above it don't: `_ -> 0`. Inside a variant's
brackets, a plain name binds that field, and a pattern matches only what it
names, at any depth: `Err(NotFound) -> 2` handles one error, and
`Some(Ok(Coins(count)))` one variant inside two others. Arms are tried in
order, so a later `Err(other)` handles the errors left. Anything in front of a
variant names the type matched there, written any way that type can be:
`Coin.Copper` or `Shop.Coin.Copper`, but not `Purse.Copper`. An error is made
with braces, so its pattern can name its fields in braces too, in any order:
`Blocked { reason, at: when }` binds `reason`, and binds `at` to `when`. It
names every field, or leaves the braces out. A whole number, written as
anywhere else (`0`, `-1`, `0x4F`, `1_000`), matches an `Int`, on its own or
inside brackets as in `Some(0)`. A match on an `Int` ends with `_`, unless the
`Int` has a `Range` of at most 256 numbers and each of them has an arm. A call
has the `Range` on its function's or port operation's result, and a `let`
that's never `set` has the `Range` of what it's given, as well as its own. A
remainder `x % k` counts as having the `Range` 0 to `k - 1` when `x` is never
below 0 (its `Range` starts at 0 or above, or it's a `length()`) and `k` is a
number above 0 known as the program is compiled, so `match frame % 4` needs
arms for 0 to 3 and no `_`. Inside brackets, a name that binds the field
handles the numbers left as well.

### `?` and `or`
How failure is handled. `?` passes a failure up when the body's error type
includes it. An enum that declares variants of its own beside its
`include`s, such as `Closed`, only passes up through an error type that
includes that enum; one without them passes up wherever every error it
includes does. `or` fails with a more specific error instead. `or` works on a
`Result`, on an `Option` (failing when it is `None`) and on a `Bool` check.
A `Result` that is neither passed up nor the body's result doesn't compile.

### Result
What a body that can fail gives back: `Result<Cargo, Cargo.Error>`. A body
whose last line is a plain value counts as success, so a service returning
`Result<Unit, ShippingError>` can end with a port call. Its error side is an
error, an error set or an enum of them, so `Result<Int, Int>` doesn't compile.

### Error set
All of an aggregate's errors at once, written `Cargo.Error`. An enum can
`include` error sets and single errors, so one type covers every way a
service can fail. An aggregate with no errors, such as `HandlingEvent`, has
an empty set: it never fails, so any error type can pass it up.
Only the aggregate's own context can name its error set.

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
those its lambda gives back `true` for as one list each, empty ones included, and joining with `+`; a list of entities also has `get`, `contains`, `replace` and
`remove` by identity, and has no `set`, since an entity is found by its identity. Options: `is_some`, `is_none`, `map`, `unwrap_or`.
Results: `is_ok`, `is_err`, `map`, `map_err`, `unwrap_or`. Every method is
called with brackets, even one that takes nothing: `names.length()`,
`found.is_none()`, `stock.keys()`. Only fields are read without them, such as
`score.value` or a record's own fields.

### Map
Keys, each with a value, imported with `import { Map } from Std.Collections`:
`let berths: Map<String, Int> = ["CNHKG": 4, "FIHEL": 2]`, or `[:]` when empty.
`get` gives an `Option` of a key's value, `set` and `remove` give a changed
copy, and `contains`, `length`, `is_empty`, `keys` and `values` read it.
`keys` and `values` come out in the order the keys were added, also after a
map is saved and read back: setting a key it already has keeps its place, and
removing one moves the keys after it down one place. Two maps are equal when
they hold the same keys with the same values, in any order. A map holds as
many entries as the largest `Length` constraint on its type allows, 16 when
there is none.

### Set type
Items of one type, each held once, imported with `import { Set } from
Std.Collections`: `let seen: Set<Int> = [3, 1]`, or `[]` when empty, where a
set is expected. `add` and `remove` give a changed copy, and `contains`,
`length`, `is_empty` and `items`, a list in the order they were added, read
it. Two sets are equal when they hold the same items, in any order. A set
holds as many items as the largest `Length` constraint on its type allows, 16
when there is none.

### Bytes
A sequence of bytes, each from 0 to 255, for file contents, saves and network
messages. Written as a list of numbers where `Bytes` is expected:
`let header: Bytes = [0x44, 0x4E, 1]`. It has `length`, `is_empty`, `get`
(an `Option<Int>`), `set`, `add` and `slice`, and joins with `+`:
`header + [0, 1]`. `get_u16` and `add_u16` read and write a number from 0 to
65535 in two bytes, the low byte first, as the Z80 and 6502 keep them;
`get_u16_be` and `add_u16_be` put the high byte first, as the 68000 does. `Std.Text` turns text into bytes with
`to_bytes`, and back with `to_text`; `Std.Encoding` writes them as hex or
base64 and reads them back, and gives their CRC-16 or CRC-32. Each `Bytes` is kept in the most values
it can need, as a string is; see Capacity.

### Open file

A file a program opened with `Files.open(path)`, to read it in parts
without opening it again for each one. `open` gives back a `File`, each
`Files.read_from(file, length)` gives back the next part of up to `length`
bytes, and none once the file has ended, and `Files.close(file)` lets it go.
A `File` that's been closed reads nothing: `read_from` fails with
`Unreadable`, even if another file has been opened since. `StdioFiles`
keeps as many files open as there are task slots, or `FOPEN_MAX` in a
program without tasks, and `open` fails with `NoRoom` once they're all in
use, so a file left open uses one up until the program ends.

### Standard context
A set of built-ins a context imports before using, like any other context:
`import { trim, split } from Std.Text`. `Std.Text` has `contains`,
`starts_with`, `ends_with`, `index_of`, `to_upper`, `to_lower`, `trim`,
`slice`, `split`, `lines`, `replace`, `repeat`, `pad_left`, `pad_right`,
`code_at`, `to_int`, `to_decimal` and `to_bytes` for strings, `to_hex` for
whole numbers, `from_code` and `from_hex`, `join` for a list of strings, and
`to_text` for bytes. `Std.Numbers`
has `Decimal`, `max`, `min`, `abs`, `clamp`, `pow`, `sign`, `sqrt`,
`checked_add`, `checked_subtract` and `checked_multiply`. `Std.Collections` has `Map` and `Set`.
A standard name can also be written in full, with its context in front,
`Std.Collections.Map<String, Int>`, `Std.Numbers.Decimal<2>` or
`Std.Time.Date`, and then needs no import, as `Dungeon.Room` needs none.
`Std.Encoding` has `to_hex`, `to_base64`, `crc16` and `crc32` for bytes,
`from_hex` and `from_base64`, which make bytes from text, and
`percent_encode` and `percent_decode` for strings. `to_hex` is a method, so
the value it is called on picks the context; `from_hex` means what the
context imports it from, and a context can't import it from both.
Each file of a context sees what any of them imports. Standard contexts need
no place in the domain's `contexts`, and no `uses` line.

Some standard contexts are written in Croft and join the program when it
imports from them or writes one of their names in full, such as
`Std.Files.FileError.NotFound` or `Std.Time.days_between`.
`Std.Files` has the `Files` port, with `read`,
`read_part`, which reads up to a length from an offset, `size`, `write`,
`append`, `exists`, `remove`, `list`, which gives the names in a folder in
byte order, each folder's ending in `/`, `make_folder`, which makes each
folder on the way, `copy`, for a file of any size, `rename`, and `open`,
`read_from` and `close`, for an open file, its errors `NotFound`, `NoRoom` and
`Unreadable`, the enum `FileError` that includes them, and the `StdioFiles`
adapter, which uses C's stdio: `Files = "StdioFiles"` in `croft.toml`. Its
`list` and `make_folder` need POSIX, so they fail with `Unreadable` on
machines without it. It fails with `NotFound` only when nothing is at the
path, or a file is written, appended to, copied or renamed into a folder
that isn't there, and with `Unreadable` for a file that is there but can't be opened,
which `exists` still finds; a machine whose C has no POSIX `ENOENT` can't
tell the two apart and fails with `NotFound`. It never cuts a path short:
one longer than 255 bytes, or with a NUL byte in it, fails with `Unreadable`.
Its `write`, and so `FileStorage`'s saves, write the whole file beside it
first, under the same name with its last character changed to `~` (`!` for
a name that already ends in `~`), then rename that over the file, so a write
that fails part way leaves the old file as it was. On a POSIX machine it
fails with `Unreadable` when a file is already at that name, and leaves it
alone; it writes the file a symbolic link points to, keeping the link, and
the new file keeps the old one's permissions.
`Std.Http` has the `Http` port, with `get`, `post`, `put` and `delete`. Each
takes a URL of up to 1024 characters and a map of up to 8 headers to send,
`[:]` for none, and `post` and `put` take a body after them. Each gives a
`Response` (its `status`, its `headers` as a map with names in
lower case, leaving out a name longer than 64 characters or a value longer than
`HEADER_LENGTH`, and joining the values of a
header that comes more than once with `, `, its `cookies`, each `set-cookie`
value on its own in the order they came, up to 8, and its `body`) or an
`HttpError`:
`Unreachable`, `TimedOut` or `TooLarge`, which means the body is longer than
`BODY_LENGTH` bytes. Its `CurlHttp` adapter uses libcurl,
which also handles HTTPS, so a program that binds it is linked with `-lcurl`.
It follows at most 10 redirects (301, 302, 303, 307 and 308) and gives the
last answer's status, headers, cookies and body. A 303 turns any request into a `get`
and a 301 or 302 turns a `post` into one, each leaving the body behind; 307 and
308 keep the method and the body. It speaks only http and https, redirects included: any other URL,
such as `file:///etc/passwd`, and an eleventh redirect fail with `Unreachable`.
`Std.Http` also has the `Server` port, for answering requests rather than
making them. `Server.listen(port_number)` starts listening on every network
interface, or fails with `PortInUse` or `CantListen`. `Server.accept()` waits
for the next connection and gives it back as a `Connection`, or `None` when
the server isn't listening. A program spawns a task for each connection, and
the task calls `Server.read(connection)` for each request on it, which gives
back a `Request` (its `connection`, `method`, `path`, `query`, `headers` with
names in lower case, and `body`), or `None` once the connection has closed.
`Server.respond(request, response)` answers it with a `Response`, whose
status must be from 100 to 599. A body too large to hold at once goes in
parts: `Server.begin(request, response, length)` sends the status, headers
and cookies with a body of `length` bytes, `response.body` being the first
part, and each `Server.send(request, part)` sends the next. Other tasks get
a turn between parts, and a task's frame only holds one part. A connection
stays open for the next request unless the client asks to close it, or a
streamed body ends up longer or shorter than its `length`. A file is sent
whole with `Server.send_file(request, response, path)`, which sends
`response`'s status, headers and cookies, then the file as the body,
without its bytes passing through the program. It fails with `NoFile` when
there's no file at `path` the program may read, and with `NotAFile` for a
folder or anything else that isn't a file, before anything is sent, so the
program can answer some other way. `SocketServer` sends the file with the
machine's `sendfile` where it has one. The adapter answers a request
that's broken with 400, one too large for its fields with 413 and one
that's too slow with 408, then closes the connection, so Croft code never
sees it. Its `SocketServer` adapter uses POSIX sockets. How long a client
gets to send a request, to send the next one on an open connection and to
take a response are set in `croft.toml` with `request_timeout`,
`idle_timeout` and `send_timeout`, in seconds, under the target's `server`
table. They're 30, 60 and 30 when it doesn't say. A `Response`'s body holds
up to `BODY_LENGTH` bytes, a constant of `Std.Http` that the target's
`body_length` sets under the same table, 16384 when it doesn't say. Only
response bodies take that size, so a page needn't make every `Bytes` in the
program as large, and a body larger than it goes out in parts with
`Server.begin` and `Server.send`, or straight from a file with
`Server.send_file`. `croft check` checks a body it can work out against
16384. In the same way, a `Request`'s `path` holds up to `PATH_LENGTH`
characters and its `query` up to `QUERY_LENGTH`, which the target's
`path_length` and `query_length` set, 1024 each when it doesn't say. A
request with a longer path or query gets 414 from the adapter. A server
that only needs short URLs can lower them, so each request takes less
memory. Every header map in `Std.Http`, on a `Request`, on a `Response` and
in the client's requests, holds names of up to 64 characters and values of
up to `HEADER_LENGTH`, which the target's `header_length` sets under the
same table, 256 when it doesn't say. The adapter leaves out a request's
header that's longer, and a `Response` with one fails its check. A server uses more than one core when its target sets `processes`
under the same table, such as `processes = 8`, or `processes = "cores"` for
one on each core: `Server.listen` opens the port, then starts that many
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
`Std.Random` has the `Random` port, with `between(low, high)`, a whole number
from `low` to `high` with both ends included, and two adapters. `SeededRandom`
(`Random = "SeededRandom"` in `croft.toml`) is a xorshift32 generator, seeded
from C's `time` and the process id the first time it's used, so it's no good
for anything secret. `SystemRandom` reads the operating system's own random
numbers (`arc4random_buf`, `getrandom`, WASI's `random_get` or `/dev/urandom`)
and stops the program when there are none to read. `low` above `high` breaks
`between`'s contract.
`Std.Time` has the values `Date`, a `year` from 1 to 9999, `month` and `day`
on the Gregorian calendar, only ever a day its month has, so 30 February and
29 February 2025 are no date, and `Time`, an `hour`, `minute` and `second` on a
24-hour clock, the `Clock` port, with `today`, `now`, `wait` and `elapsed`,
and the functions
`days_between` and `add_days`, which count leap years. It exports the
rules behind `Date` too, the constraint `DayInMonth` and the function
`is_leap_year`, for a program's own constraints. Its `SystemClock`
adapter uses C's `time` and `localtime`: `Clock = "SystemClock"` in
`croft.toml`. A machine with no clock gives 1 January 1970 at midnight.
`Clock.wait(milliseconds)` waits before carrying on. A task gives up its
turn while it waits, so the other tasks run, and anywhere else the whole
program waits. `Clock.elapsed()` gives the milliseconds since the program
first used the clock, on a steady clock that changes to the time of day
don't move. It's for measuring how long something took, and it starts
again from 0 after about 24 days.

## The outside world

### Port
What the domain needs from the outside world, by signature only. An
operation's contract, such as `low <= high`, is kept by each caller, whatever
adapter fills the port.

### Repository
A port for keeping one aggregate, which only the aggregate's own context
calls; other contexts call a service it exports.
`repository Cargos for Cargo` on its own has `find` and `save`: `find` fails
with the aggregate's errors or a `StorageError`, and `save` with a
`StorageError`. Or it declares its own
operations, named in the ubiquitous language:
`repository Cargos for Cargo { fn awaiting_customs(): Result<List<Cargo>, StorageError> }`.
Each operation takes or gives back only that aggregate, its identity or plain
values, and can fail with a `StorageError`. Each target binds the repository
in `croft.toml` to an adapter written for the repository itself, to keep
aggregates its own way, or to an adapter for `Storage`, which keeps the bytes
the compiler makes from each aggregate under a key such as `carg12` for
cargo 12: `MemoryStorage`, the default, `FileStorage`, or one of the
program's own. `Storage` can only provide a find by identity, giving an
`Option` or failing with `NotFound`, a save and a remove.

### Storage
The built-in port that repositories keep their aggregates through: `load`
gives the bytes kept under a key, or `None`, `save` keeps them, and `remove`
drops them. `MemoryStorage` and `FileStorage` are its built-in adapters.

### StorageError
What loading or saving an aggregate can fail with, built in to every
program with a repository: `StorageFull`, `StorageDamaged` (written by a
different version of the program, or damaged, so that what it reads back
breaks a field's type or constraints) and `StorageUnavailable`.

### Arguments
The port in `Std.Console` that gives a program its command-line arguments,
with no import needed. A service lists it in `calls`, then reads
`Arguments.all()` for a `List<String>`. Every target supplies it; targets
without a command line, such as the ZX Spectrum, give an empty list. With
checks on, an argument longer than a string, or more arguments than the
list holds, stops the program rather than being cut short.

### Console
The port in `Std.Console` that prints and reads lines, with no import
needed: `Console.print("hello")` in a service or domain that lists it in
`calls`, `Console.write` and `Console.write_bytes` for text and bytes
without a new line, `Console.print_error` for the error output, and
`Console.read_line()` for an `Option<String>`, None at the end of the input.
Every target supplies it, so `croft.toml` names no adapter for it. A
program's own port called `Console` replaces it.

### Environment
The port in `Std.Console` that reads the program's environment variables,
with no import needed: `Environment.get("HOME")` gives an `Option<String>`,
None when the variable isn't set. Every target supplies it, through C's
`getenv`; targets without environment variables give None. With checks
on, a value longer than a string stops the program rather than being cut
short.

### Process
The port in `Std.Console` for the running program, with no import needed:
`Process.exit(code)` stops it at once with an exit code from 0 to 255.
Every target supplies it, through C's `exit`.

### Adapter
Implements a port, usually in a `Platform` context: `adapter FixedClock for
Clock { ... }`. Must provide every operation the port declares. Which
targets use it is chosen in `croft.toml`, so one adapter can serve several.
It can be written with a [header line](#header-line),
`adapter FixedClock for Clock`, and every part of a split adapter names the
same port.

### Starting value
What a field holds when it is left out, written after its type and
constraints: `lives: Int where Range(0, 9) = 3`. Values, entities,
aggregates, events and errors may give their fields one; every adapter field
needs one, which it holds when the program starts:
`voyages: List<String> where Length(0, 8) = ["V100", "V200"]`. An enum
variant's fields have none, since they are given like arguments.

### Native
Calls a C function from an adapter: `native terminal_next_report()`.
Only allowed inside adapters. Its prototype in `program.h` is written from
the calls: a whole number whose own `Range` fits 8 or 16 bits is passed as
the `croft_ranged_*` type that holds it, and any other as a `croft_int`.
Since a `Range` can read a constant a target sets, `program.h` also gives
each whole number a type name made of the native's name and the
argument's, such as `air_draw_sprite_x`, and native C declares the
parameter with that name, so the same C builds for every target. A
plain enum is passed as its variant's number, 0 for the first, in the enum's
own C type, and `program.h` has a `#define` naming each number.
`program.h` declares every native the adapters call, and also defines
`CROFT_USES_` and the native's name, such as `CROFT_USES_air_draw_map`, for
each one the program still calls once unused functions are left out. Native
C can wrap a native in `#ifdef` with it, so programs that never call it
don't carry its code.

### Translation
The anti-corruption layer: maps one context's term to another's, such as
Routing's edges to Shipping's legs: `translation LegFrom(edge: Edge): Leg`.

## Compiler

### Source file
A file of Croft code, ending in `.croft`, or in `.cro` on machines whose file
names are limited to 8.3. Either is read in capitals too, as in `CARGO.CRO`.

### Project
A folder of source files compiled together as one program, with a `croft.toml`
when it needs more than the default. A folder inside it that has its own
`croft.toml` is a project of its own, so its files are left out, as Cargo
leaves out a package kept inside another.

### Package
A project whose contexts another program uses. The program lists it in
`[dependencies]` in its project file, by a folder (`tariffs = { path =
"../tariffs" }`) or by a git repository and a version tag (`git = "...",
version = "0.1.0"`, fetched at `v0.1.0` into a cache every project shares),
and imports its contexts with the package's name in front, in PascalCase:
`import { duty } from Tariffs.Customs`. Inside the package, its contexts name each other without it. Only
the contexts the program reaches are read, and the package's domain and
targets are left out. Its `[adapter.<name>]` tables come with it, so a
program builds the C an adapter needs only on targets that bind it. A package can list packages of its own. The program gets one version of each,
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
`E12 Screen.fill` in place of `Screen.fill: column must satisfy Range(0,
LAST_COLUMN)`, so the messages don't take room on a small machine. The build
writes every message the program can stop with, by its code, to `errors.txt`
beside the C. Codes are numbered in the order the messages come in the C, so
they can change when the program does.

### Project file
`croft.toml`, beside the source files. Like Rust's `Cargo.toml`, it holds what
is about the build rather than the domain: the program's name, and for each
target the adapter that fills each port (`Clock = "SystemClock"`), the C
files holding its native functions, the number of task slots (`tasks`), the
server's timeouts (`[target.desktop.server]`), and optionally a `main` operation to run instead of the domain. A project without one runs its domain on one
`desktop` target with no adapters.

### Machine
What a target builds for, named by its `machine` setting (`machine =
"spectrum"`). An adapter's `[adapter.<name>]` table can have a table for each
machine (`[adapter.NativeDisplay.spectrum]`) with the C it needs there only,
and a target that binds the adapter builds the adapter's own C and the C for
its machine. Such a target has to say which machine it's for.

### Domain
The whole program: `domain Logistics { ... } = { ... }`, one per program, outside
every context. Like a function, it has a contract block and a body. The
contract block holds the context map, imports what the body needs from the
contexts with `import`, and names the ports it calls with `calls`. The body runs
first: it sets up each context's starting data through services those
contexts export, then runs the program. It ends with `Unit`, and can pass
up any error with `?`; the program then prints the error's name on
standard error and stops with exit code 1.

### Context map
The `contexts` block of the domain: every context, and which contexts each one
uses, downstream first: `Shipping uses Routing` says `Shipping` is downstream
of `Routing`. A context may only import from contexts it uses directly, and
the `uses` lines may not go round in a circle. A context with no relationships
is written on its own.

### Main
A service's operation a target runs instead of the domain, named by `main`
under that target in `croft.toml` with its service in front, such as
`main = "Checks.run"` for a test entry point. It takes no parameters. It
doesn't have to be in its service's `export`, since it's where the program
starts rather than a caller.

### Target
A machine to build for, such as `spectrum_48k`, `atari_st`, `desktop` or `test`.

### Check
Reading, parsing and checking a project, and the rules each of its targets
sets, such as its `stack`, without writing or building any C (`croft check`).

### Compile
Checking a project, generating code and building it (`croft compile`).

### Diagnostic
An error the compiler reports, with its file, line and column.
