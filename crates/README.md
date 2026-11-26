# The Rust crates

isard's Rust is one workspace (`Cargo.toml` at the root) in two places, while the code moves to its target
architecture in the same repository:

- **`crates/`**: the target architecture, built from the decisions recorded in
  [where the domain code lives](../docs/contribute/domain.md). It holds [`geodesy`](geodesy/) (ellipsoids, geoid,
  projections, ECEF and east-north-up frames) and receives each notion as it is ported.
- **[`legacy/crates/`](../legacy/crates/README.md)**: the former base (`core`, `scene`, `engine`, `renderers/*`,
  `tiles3d`, `lidar`, `weather`, `tools`), which the npm package and the native app still build on. Frozen: fixes only.

A crate of `crates/` never depends on one of `legacy/` (`bun run lint`, `scripts/lint/dependency-rule.ts`): the
target is rebuilt notion by notion, not on the code it replaces, so that `legacy/` can go once everything is ported.
The reverse is allowed, and `apps/` and `packages/` use both.
