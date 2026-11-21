# isard-test-scenes

The scenes the renderers' tests draw alike: `isard-wgpu`'s native tests (`renderers/wgpu/tests/native.rs`, through
the page's API) and `isard-metal`'s (`renderers/metal/tests/pictures.rs`, from the scene's layers), and the next
renderer's (Vulkan, #529). Only their data: a scene's center and size, its layers' points, polygons, lines, styles,
the flow's field, the labels and their glyphs, the models' instances, the points picked, the splats' GLB, a point
cloud's COPC file (`copc_file`, served a range at a time: `copc_range`; the same points in Lambert-93, and as an EPT,
a Potree 2.0 and a Potree 1.8: `copc_lambert93_file`, `ept_files`, `potree_files`, `potree1_files`), the clipping
volumes cutting them
(`TILESET_CLIP`, `SPLATS_CLIP`, `COPC_CLIP`), and how two pictures are compared (`color_delta`, `THRESHOLD`,
`MAX_DIFF`). The COPC file is written here with `laz` (its root compressed as a COPC file holds it), so that both
renderers read a real file the native layer fetches by range requests, without a fixture of megabytes.

Why a crate: each renderer makes its layers from the same data its own way (wgpu through the page's API, Metal from
`isard-scene`'s layers), so that a scene written once is the same scene in every renderer's test, and a renderer's
test is its own code only. It is a dev-dependency of the renderers, never published nor in an engine's build.

What the renderers compare with is wgpu's output, in `renderers/wgpu/data/native/`: its pictures, its picking's
answers, the model both draw (`ISARD_NATIVE_UPDATE=1 cargo test -p isard-wgpu --test native` writes them).

```sh
cargo test -p isard-wgpu --test native && cargo test -p isard-metal --test pictures
```
