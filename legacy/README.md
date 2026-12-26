# legacy

The former base of isard, kept in the repository while the target architecture is built in [`crates/`](../crates/README.md).
[`legacy/crates/`](crates/README.md) holds the last of its crates, `renderers/wgpu`: the engine exported to JavaScript,
which the npm package and the native app still build on.

It is frozen: fixes only, no new notion. A notion leaves `legacy/` when it is ported to `crates/`, following the rules
of [where the domain code lives](../docs/contribute/domain.md); no crate of `crates/` depends on `legacy/`
(`scripts/lint/dependency-rule.ts`).
