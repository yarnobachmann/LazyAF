# Contributing to LazyAF

Bug reports and pull requests are welcome. For a larger feature, open an issue first.

## Setup

See "Build from source" in the [README](README.md).

## Before opening a pull request

```powershell
npm run build
```

```powershell
cargo fmt --all
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo test --workspace
```

- Keep automation logic in `crates/engine`, behind the `Sink` and `Clock` traits, so it can be tested without moving a real mouse.
- The types in `src/types.ts` mirror the Rust serde types. Change both together.
- Never leave a path where a key or mouse button can stay held down.
- Try interface changes in both themes and in compact view.
