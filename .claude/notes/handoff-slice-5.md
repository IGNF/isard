# Slice 5 handoff (vector tiles 5: renderer, picking, generated API)

Branch `vector-tiles-renderer`, worktree `agent-a21f496c6a4f0f0d8`, on origin/main 188969f3. Nothing pushed.

## Done
1-3 (earlier): frame walk in `ge::renderer::frame`; `isard_rhi::encode` traits, Metal on them; ge `renderer::encode`.
4. `isard_rhi::wgpu::encode`: `WgpuPipelines` (module + overrides; per pipeline, the groups its vertex/fragment entry
   points read, layouts reflected by naga and shared by content; uniforms at binding 0 dynamic, size = struct span;
   textures filterable when sampled by a linear sampler; samplers linear / `isard_nearest` / comparison; writable
   storage FRAGMENT only), `Pipeline` (+ `render()` for the raster pass), `WgpuPass` (groups via `Memory::try_group`,
   key gains `GroupKey::layout`; dedupe of a group already bound under the pipeline). `Memory::keep_buffer`.
   `encode::ColorFormat::Pick`, `Attachments::depth: Option<TargetFormat>`; ge `make` gives Depth pass the Packed
   color, Pick the pick color. naga now under the `wgpu` feature (web wasm grows; parse once per module).
5. wgpu legacy on it: `render/draw.rs` = `encode`/`encode_from`/`encode_node` over ge; `Shared.backend` +
   `Shared.pipelines` (`MaterialPipelines`); `FramePass` keeps a `StencilUse` (`parts()`); off-frame nodes through
   `encode_node`; views are `ViewGroup { buffer, uniforms (rhi handle), group }`; `Encode` gains `view_uniforms`,
   `size`, derives Copy. Deleted: `draw/steps.rs`, `draw/blocks.rs`, `draw/groups.rs`, `tiles3d/materials.rs`,
   `passes/depth_copy.rs`, `Materials`, the per-layer `Pipelines`/`Steps`, custom layouts/samplers in `render.rs`.

## Checked
`cargo test -p isard-metal` 35 ok. `cargo test -p isard-wgpu --test native`: 47/49; fails:
- `picking_over_relief`: `RasterPass::encode_depth`/`encode_pick_depth` (hand-written) bind the legacy view group
  (non-dynamic, V|F|C) and their own ground group to a pipeline from `shared.backend` (reflected layouts). Fix: draw
  the relief's depth/pick from the ground's list (`map.ground` is a ge `Resources`) through `render::draw::encode`
  with the view's `uniforms`, then delete `relief_pipeline`, `ground_group`, `Pipeline::render`.
- `copc_edl_clipped`: the LiDAR HD files answer 404 (external data); check on main before blaming the branch.
Not run: clippy, `bun run lint`, `isard draws` diff vs main, `bun run build` + T7 images, profile.

## Done 2026-12-01 (commit after 3b6ad7bb)
- `picking_over_relief`: the relief's depth and pick drawn from `Ground::relief_list` (scene) through
  `render::draw::encode`, uncut (`clipped: false`: the ground is not cut in color, so neither its depth nor its pick;
  Cesium/three.js make depth/pick follow the color pass); `relief_pipeline`, `record_relief`, `encode_depth`,
  `encode_pick_depth` deleted.
- `copc_edl_clipped` was the branch, not the 404s: the frame walk got `clip: NO_CLIP`, so off-frame nodes (EDL)
  never took their clipped variants; now `clip: self.clip_in(view)`.
- native 49/49, workspace clippy clean (5 legacy findings fixed, `cargo fmt`).

- `bun run lint` clean; visual tests vector, vector-geometry, vector-3d, vector-night, vector-relief, buildings: 18/18
  alike. Then naga out of the web's engine: `isard_rhi::reflect` (neutral `Reflected`, naga
  only under feature `reflect`), `Pipelines::module(wgsl, &Reflected, constants)`; the core's modules in the generated
  versioned `graphic-engine/src/shaders/reflected.rs` (`ISARD_UPDATE=1 cargo test -p isard-graphic-engine --test
  shaders`, checked by it); a custom material's from its description (`custom::reflected`, contract test vs naga;
  engine entry points' reads in `LAYER_ENTRIES`; `u` left out without uniforms). wasm 851.2 KB gzip (main 872.9),
  budget 894. Lint clean, native 49/49, visual 30/30 (vector set, buildings, shader-layer, effects, 3d-tiles,
  models, point-cloud).

## Perf 2026-12-01 (perf:main, both sides under the same load ~3.3-4.9): SLOWER, not shippable
main-thread ms/frame main -> branch: vector-3d 1.5 -> 2.5, vector-night 3.3 -> 5.6, react/vector-3d 1.5 -> 2.6,
wind 0.9 -> 0.9 (within noise), wind-streets 1.4 -> 2.4; heap vector-night 112 -> 142 MB; fps 60 and draws/frame equal.
`isard draws` same as main. Next: agent perf-regression (suspect first: bind groups made every frame, the group
cache `KEPT` = 4 per owner thrashing with reflected layouts; then per-frame allocations in WgpuPass / encode).
Full output: .claude/notes/perf-slice-5-2026-12-01.txt: rerun `bun run perf:main` after the fix.

## Remaining, in order
1. (lint, visual done) `isard draws` vs main, then the old item: (trades.json lists deleted modules?), `isard draws` text vs main, `bun run build` + visual tests
   vector, vector-geometry, vector-3d, vector-night, vector-relief, buildings. Web risk: R32Float/uint tables read
   with textureLoad must reflect unfilterable; a module with two entry-point groups not bound by a draw.
2. Perf: group cache `KEPT` = 4 per owner; with reflected layouts a uniform owner may need more keys (thrash =
   bind groups made every frame). Micro-measure `bun run profile vector-3d` branch vs main (CPU per frame).
3. Then items 2-6 of the earlier list: Metal leftovers into rhi/ge and delete `legacy/crates/renderers/metal`; the
   frame function in `renderer::frame`; picking by ids (T8); `VectorTiles` in Rust + wasm-facade; trace-a-path.

## Commands
    cargo test -q -p isard-rhi --features wgpu --lib wgpu::encode
    cargo test -q -p isard-metal
    cargo test -q -p isard-wgpu --test native
    cargo clippy -q --workspace --all-targets --all-features -- -D warnings
