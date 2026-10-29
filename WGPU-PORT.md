# Porting the engine to wgpu (#146): working notes

Temporary, on `wgpu-engine` only: this file is deleted before the branch is merged into `main` (the switch to 2.0).
The plan and each step's report are in issue #146.

## Resuming

```sh
git fetch && git checkout wgpu-engine && git pull
bun install
rustup target add wasm32-unknown-unknown   # if missing
bun run build                              # builds isard_webgpu and isard_webgl2 too
bun run port basic relief flood globe      # where the port stands
```

`bun run port <examples>` opens each example on WebGPU, then on the WebGL2 fallback (WebGPU hidden from the page),
and prints the page's errors and the WebGL2 engine's methods not ported yet (`window.__isardMissing`); screenshots in
`port-<example>-<renderer>.png` (ignored by git). Options: `--renderer=webgpu|webgl2`, `--camera='{"zoom":1.5}'`,
`--wait=ms`; on Linux `CHROME_PATH=…` and `--angle=vulkan` (headless on the GPU), `https_proxy` behind a proxy.

## Where things are

- `crates/engine-wgpu` (crate `isard-wgpu`, `wgpu =30.0.1`, wasm32 only): one crate built twice, `isard_webgpu` and
  `isard_webgl2` (feature `webgl`). Same exports as `crates/engine`, ported one by one.
  - `engine.rs` and `engine/`: the engine, the camera, the settings, the frame loop.
  - `render/`: `backdrop` (sky, globe), `raster` (pools, the stack's pass, `vertex.wgsl` shared by the ground's
    pipelines), `ground` (ground layers), `view` (the view's uniforms, group 0 of every pipeline), `grid`.
  - `layer.rs`: `Layer::prepare` (load, write buffers) then `Layer::encode` (into the frame's pass).
- `crates/geo/src/raster`: the raster tiles' bookkeeping (`cache`, `data`), shared by both engines.
- TypeScript: `engine-loader.ts` (`rendererKind`, the two modules), `map/engines.ts` (`createAsync`; the `porting` proxy
  lists the missing methods), `src/engine-type.ts` (the map typed with both engines' methods while porting).

## Done

TS wiring, camera and interactions, settings, sky and globe, raster layers and relief, layers, ground layers in WGSL
(the `relief` and `flood` examples, the ground page).

## Next

1. Vector layers: lines, circles, fills (`render/features` in `crates/engine`).
2. Extrusions, symbols (glyph and icon atlases), the basemap's vector tiles.
3. Network (the prototype's techniques: `prototypes/wgpu-network` on branch `wgpu-prototype`), flows.
4. 3D: 3D Tiles and their drape, models, trees, point clouds, panoramas; then rewrite the 10 unit tests of the engine
   with 3D Tiles loaded later (one module now).
5. The engine's passes: shadows, night, viewshed, swipe, surface queries, picking, quality, multisampling for the 3D.
6. Custom layers: the `GPUDevice` on WebGPU, the WebGL2 API on the fallback; the three.js example on three's WebGPU
   renderer.
7. The switch: every visual test passing, the profiler checked; remove `crates/engine`, `src/engine-type.ts`, the
   `porting` proxy, the old engine's options (`wasmUrl`, `coreWasmUrl`) and this file; size budgets for the new
   modules in `scripts/size.ts`.

## Decided

- No period with both engines published: the page uses the new engine on this branch; `main` keeps the WebGL2 one.
- Ground layers in WGSL (breaking, for 2.0): `fn ground(offset: vec2f) -> vec4f`, uniforms declared with their
  types and read as `u.<name>`, textures by name, `isard_linear` / `isard_nearest`.
- Custom layers both ways (see Next, 6).

## Pitfalls met

- The WebGL2 fallback guesses a texture array's kind from its layers: one makes a 2D texture, a square multiple of 6
  a cube array. Use `render::array_layers`.
- A copy from an `ImageBitmap` runs at submit: close the bitmaps after it (`RasterSource::release`).
- A buffer written during a frame holds its last content for every draw of the frame: record the draws, write the
  buffers once, then encode.
- A pass with a depth attachment needs every pipeline to declare it (`render::no_depth`).
- WGSL wants derivatives (`fwidth`, `textureSample`) before any branch that depends on the pixel; `patch` is a
  reserved word.
- WGSL errors come as GPU errors: reported in the console (`on_uncaptured_error`, error scopes), never a panic.
- Unit tests: 10 fail, all about the engine with 3D Tiles loaded later; expected until the 3D port.
