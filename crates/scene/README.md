# isard-scene

> **The scene without a GPU ([#529](https://github.com/IGNF/isard/issues/529)).** The layers' state and what they
> prepare each frame: their draws said in the core's draw lists (`isard_core::draw`), what they keep on the GPU held by
> handle through its memory port (`draw::gpu`), their groups described (`draw::Bindings`). A backend draws them:
> `isard-wgpu` on WebGPU and its WebGL2 fallback, `isard-metal` on Metal, another one (Vulkan, DirectX 12, a host's
> engine, #538) from the same lists. Nothing here names a graphics API, and the lint keeps it so
> (`scripts/lint/dependency-rule.ts`): it imports the core, never wgpu, the browser or a renderer. Two trades' folders
> import their pure crate as well: the flows (`weather::flow`) `isard_weather::flow`, the models and the 3D Tiles
> (`city::meshes`, `city::models`, `city::tiles3d`) `tiles3d` (their decoded meshes, their rigs, a tile's
> quantization); and the 3D Tiles `isard_geodesy::body` (a tile's up and height over the ellipsoid: geodesy is owned
> apart, never copied); the base never does. `isard-wgpu` already held all three, so the engine's WebAssembly modules
> carry no new code for it. Its tests are in its modules (no `tests/` nor `data/` yet).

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
| `city::images`         | a 3D tile's or a model's image in the GPU's memory as the browser's workers make it: a KTX2 image transcoded (feature `basis`), an opaque one compressed in BC1 or ETC1 (`Gpu::compressed`), else RGBA8 mipmapped                                                                                                                   |
| `city::meshes`         | a decoded glTF mesh in the GPU's memory: its primitives' buffers (16-bit indices where they fit, features or skin; a 3D tile's vertices quantized in its box), its images (mipmapped images of the memory), base colors and morph targets, a 3D tile's points                                                                       |
| `city::models`         | the model layer: its mesh at many instances, those the camera can show and those the camera or the sun can written after all of them, its palette posed, its primitives' uniforms; a draw per primitive and part (`ModelPart`)                                                                                                      |
| `city::tiles3d`        | the drawing half of a 3D Tiles layer: a tile's content (`Tile`: its mesh, its features' colors), the frame's tiles in order (the finest, then the stand-ins by level: `Stencil::Level`, each draw its reference), a slot of uniforms a tile, the layer's, the draw list of their primitives then their points                       |
| `cartography::symbols` | the symbol layer: its labels' tables, quads and fades (`isard_core::cartography::symbols`), drawn over the frame's glyph and icon atlases (`Images::glyphs`, `Images::icons`), tested against the depth or hidden behind the scene's (`Images::scene_depth`); the tables grown with room for the next labels                        |
| `cartography::vectors` | the vector tiles drawn as geometry: their tiles (`vectors::tile`) and sublayers, their slots of uniforms, a frame's draw list (blocks, fills, lines, glow, circles) and its resources, the picking of their fills on the CPU; the backend adds its own passes (the pixels' colors over the relief, the lines sorted by their parts) |
| `data::circles`        | the circle layer: its points sorted by square, those in view a span of instances each, its overlay, feature tables and uniforms                                                                                                                                                                                                     |
| `data::fills`          | the fill layer: its triangles sorted by square, those in view a span of indices each; over the relief a shadow volume, its prisms held to the ground under each square, each pixel's feature read from an image the backend draws (`set_pixel_features`); the picking of its polygons on the CPU                                    |
| `data::lines`          | the line layer: its polylines cut into pieces sorted by square, a strip each, its line table, dashes and heights in space; over the relief its pieces drawn by bucket once the backend sorted them by their parts (`set_sorted`)                                                                                                    |
| `city::volumes`        | the volume layer: its prisms between their features' floors and ceilings (a table), translucent, hidden by what stands before them                                                                                                                                                                                                  |
| `networks::network`    | the network: its edges cut into pieces at a few levels of detail, the tables of its nodes' values, edges' nodes, costs and scales, its ramp; its lines and its halo drawn directly, a slot of uniforms each, or the halo left to the backend's heat map (`heat_draws`)                                                              |
| `weather::flow`        | the flow: its particles moved by its field (`isard_weather::flow`), the ring of their trails written a slot of rows a step (`Gpu::write_rows`), its segments drawn from the oldest to the newest                                                                                                                                    |
| `fills`                | the tables of a fill's triangles over the relief, by square, as the pixels' passes read them                                                                                                                                                                                                                                        |
| `backdrop`             | what is drawn behind and under the tiles: space behind the globe (its stars, the halo), the plane's sky and fog (`Atmosphere`), the globe's sphere; its uniforms and a frame's draw list (`Material::Space`, `Atmosphere`, `Globe`)                                                                                                 |
| `shadows`              | the sun's shadows and the night: the sun the page set (`Sun`), its view over the ground round the view's center, the darkening pass over the screen (`Material::Shade`: its uniforms, the depths it reads, the backend's targets)                                                                                                   |
| `effects`              | the page's effects over the frame: their WGSL, order, numbers, what they read, their uniforms (`isard_core::draw::effect`), drawn by the backend from one image into the next                                                                                                                                                       |
| `graph`                | the frame walked from its graph (`isard_core::draw::graph::FRAME`): each node the scene draws as a backend draws it (`Drawn`: its view, its target, its parts), the sun's map and the camera's depth targets of the GPU's memory (`Targets`); what the scene has no part in yet left to the backend                                 |
| `raster`               | a raster source's tiles without a network: its pool, its cache and plan, the tiles its view wants, the changes of its pool, its look, an elevation tile's altitudes written; as the relief, its altitude under a point and its tops; the requests and image copies the backend's (`RasterTiles`)                                    |
| `ground`               | the ground's draws of a frame: the tiles of a raster stack's finest source or of the relief alone, an instance of the grid each (what each layer has there, the relief's heights), their uniforms and groups (`Material::Ground`); the sources' loading stays the backend's (`GroundSource`)                                        |

## Where it goes

The layers join it one by one as #529's steps take them out of `isard-wgpu` (the vector tiles, the rasters and the
ground, the engine's own passes, then the others); the page API (`#[wasm_bindgen] impl Engine`) stays the engine's,
calling into the scene. The extrusions came first: they are the blocks both renderers draw and compare; the vector tiles followed (#529, step 3).
