# isard-scene

> **The scene without a GPU ([#529](https://github.com/IGNF/isard/issues/529)).** The layers' state and what they
> prepare each frame: their draws said in the renderer's draw lists (`isard_graphic_engine::renderer::draw`), what they
> keep on the GPU held by handle through its memory port (`isard_rhi::memory`), their groups described
> (`renderer::draw::Bindings`). A backend draws them:
> `isard-wgpu` on WebGPU, `isard-metal` on Metal, another one (Vulkan, DirectX 12, a host's engine, #538) from the
> same lists. Nothing here names a graphics API, and the lint keeps it so
> (`scripts/lint/dependency-rule.ts`): it imports the core, never wgpu, the browser or a renderer. Three trades' folders
> import their pure crate as well: the flows (`weather::flow`) `isard_weather::flow`, the point clouds
> (`lidar::points`) `isard_lidar` (their style, their points' format); the base never does. The 3D Tiles' draws and
> splats are the graphic engine's (`isard_graphic_engine::renderer::{tiles3d, splats}`). `isard-wgpu` already held them all, so the engine's WebAssembly modules carry no new code for it.
> Its tests are in its modules (no `tests/` nor `data/` yet), their memory without a GPU `isard_rhi::memory::Numbers`.

```sh
cargo test -p isard-scene
```

## What is where

Cut by trade as the core is (`scripts/lint/trades.json`, checked by `bun run lint`): a layer in its trade's folder,
the base at the root, which uses no trade.

| Module                 |                                                                                                                                                                                                                                                                                                                                     |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `frame`                | what a layer reads to prepare a frame: the GPU's memory port, the camera and its view, the relief and the raster draped on the layer (`TilePool`), the night                                                                                                                                                                        |
| `overlay`              | what the layers over the ground share: their anchor's uniforms, the page tables of the relief and of a draped raster (`Drape`), how a layer looks for its squares in view (`look`)                                                                                                                                                  |
| `features`             | the feature tables of a layer (styles, values, visibility, ramp) and its uniforms                                                                                                                                                                                                                                                   |
| `city::extrusions`     | the extrusion layer: its batches of blocks, their squares in view, its draw list and its resources                                                                                                                                                                                                                                  |
| `lidar::points`         | a point cloud's points without a GPU: a slot of uniforms a node (`Draw::of`), the look of its style (`Look::of`), the classes' palette and the ramp, the frame's list (`Material::Points`); with Eye-Dome Lighting the targets its points are lit into off the frame (`target`, `Pass::Offscreen`) and the EDL laid over the frame (`Material::Edl`, `edl_group`) |
| `cartography::symbols` | the symbol layer: its labels' tables, quads and fades (`isard_core::cartography::symbols`), drawn over the frame's glyph and icon atlases (`Images::glyphs`, `Images::icons`), tested against the depth or hidden behind the scene's (`Images::scene_depth`); the tables grown with room for the next labels                        |
| `cartography::vectors` | the vector tiles drawn as geometry: their tiles (`vectors::tile`) and sublayers, their slots of uniforms, a frame's draw list (blocks, fills, lines, glow, circles) and its resources, the picking of their fills on the CPU; the pixels' colors of their fills over the relief drawn off the frame (`vectors::pixels`: the ground points, then each tile's box marking and coloring its pixels, the layer's `stages`); the backend sorts its lines by their parts |
| `data::circles`        | the circle layer: its points sorted by square, those in view a span of instances each, its overlay, feature tables and uniforms                                                                                                                                                                                                     |
| `data::fills`          | the fill layer: its triangles sorted by square, those in view a span of indices each; over the relief a shadow volume, its prisms held to the ground under each square, each pixel's feature drawn off the frame into the layer's image first (`Material::FillFeatures`); the picking of its polygons on the CPU                                    |
| `data::lines`          | the line layer: its polylines cut into pieces sorted by square, a strip each, its line table, dashes and heights in space; over the relief its pieces drawn by bucket once the backend sorted them by their parts (`set_sorted`)                                                                                                    |
| `city::volumes`        | the volume layer: its prisms between their features' floors and ceilings (a table), translucent, hidden by what stands before them                                                                                                                                                                                                  |
| `networks::network`    | the network: its edges cut into pieces at a few levels of detail, the tables of its nodes' values, edges' nodes, costs and scales, its ramp; its lines and its halo drawn directly, a slot of uniforms each, or the halo left to the backend's heat map (`heat_draws`)                                                              |
| `weather::flow`        | the flow: its particles moved by its field (`isard_weather::flow`), the ring of their trails written a slot of rows a step (`Gpu::write_rows`), its segments drawn from the oldest to the newest                                                                                                                                    |
| `fills`                | the tables of a fill's triangles over the relief, by square, as the pixels' passes read them                                                                                                                                                                                                                                        |
| `backdrop`             | what is drawn behind and under the tiles: space behind the globe (its stars, the halo), the plane's sky and fog (`Atmosphere`), the globe's sphere; its uniforms and a frame's draw list (`Material::Space`, `Atmosphere`, `Globe`)                                                                                                 |
| `shadows`              | the sun's shadows and the night: the sun the page set (`Sun`), its view over the ground round the view's center, the darkening pass over the screen (`Material::Shade`: its uniforms, the depths it reads, the backend's targets)                                                                                                   |
| `effects`              | the page's effects over the frame: their WGSL, order, numbers, what they read, their uniforms (`isard_core::draw::effect`), drawn by the backend from one image into the next                                                                                                                                                       |
| `custom`               | the application's own WGSL drawn as a layer (the page's shader layers, a native app's): its attributes and textures given one by one, its uniforms by name, its material the core's (`isard_graphic_engine::renderer::custom`), interned again when its description grows; in the base, as no trade owns it |
| `depth_copy`           | the camera's depth copied small and read back (`Material::DepthCopy`, the graph's `Id::DepthCopy`): what is under a screen point at once, the camera's pivot and grab on the buildings as on the relief; when it copies (still, every half second while tiles arrive, once when the camera stops) |
| `raster`               | a raster source's tiles without a network: its pool, its cache and plan, the tiles its view wants, the changes of its pool, its look, an elevation tile's altitudes written; as the relief, its altitude under a point and its tops; the requests and image copies the backend's (`RasterTiles`)                                    |
| `ground`               | the ground's draws of a frame: the tiles of a raster stack's finest source or of the relief alone, an instance of the grid each (what each layer has there, the relief's heights), their uniforms and groups (`Material::Ground`); the sources' loading stays the backend's (`GroundSource`)                                        |

## Where it goes

The layers join it one by one as #529's steps take them out of `isard-wgpu` (the vector tiles, the rasters and the
ground, the engine's own passes, then the others); the page API (`#[wasm_bindgen] impl Engine`) stays the engine's,
calling into the scene. The extrusions came first: they are the blocks both renderers draw and compare; the vector tiles followed (#529, step 3).
