<img src="./branding/banner.png" alt="Croft" width="100%">

A pure functional language with checked constraints, extreme portability and high performance.

This repository contains the source code for Croft: its compiler, standard library and
language server.

```croft
module snake

// A cell of the grid, counted from the top left.
struct Position {
  column: Int & Range(0, 9)
  row: Int & Range(0, 5)
}

// An error has its own declaration, with fields as a struct has.
error HitWall { at: Position }

// The cell to the right, or HitWall past the edge of the grid.
fn right_of(position: Position): Result<Position, HitWall> {
  if position.column == 9 {
    Err(HitWall { at: position })
  }
  Ok({ ..position, column: position.column + 1 })
}
```

![CI](https://github.com/croftlang/lang/actions/workflows/ci.yml/badge.svg)

## Reference

See [croftlang.com/learn](https://croftlang.com/learn) for the language, the `croft` command
and `croft.toml`, and [editors](./editors) for VS Code and Zed.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Licence

Croft is licensed under either of the
[Apache License, Version 2.0](LICENSE-APACHE) or the [MIT licence](LICENSE-MIT),
at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in Croft by you, as defined in the Apache-2.0 licence, shall be
dual licensed as above, without any additional terms or conditions.
