# The former base's crates

What is left of the crates isard shipped before the target architecture, moved here from `crates/` on 2026-11-26 while
the target is built in [`crates/`](../../crates/README.md). It is frozen: fixes only, no new notion; a notion moves to
`crates/` when it is ported, and nothing in `crates/` depends on it (`scripts/lint/dependency-rule.ts`).

One crate is left:

| Crate                               | Package      | In one line                                                                                       |
| ----------------------------------- | ------------ | ------------------------------------------------------------------------------------------------- |
| [`renderers/wgpu`](renderers/wgpu/) | `isard-wgpu` | the engine exported to JavaScript, on wgpu (WebGPU): the ground, the layers, the passes, picking |

It drives the map of `crates/domain/map` and the layers of `crates/domain/layers` (the map with what its layers share:
`isard_layers::layered_map`), and draws them through `crates/systems/rhi`. Nothing depends on it but the native
application (`apps/native`), which opens the map in a window. The trades and the base:
[where the domain code lives](../../docs/contribute/domain.md); the rules it follows, the other crates':
[the Rust crates](../../crates/README.md#rules-the-crates-follow).
