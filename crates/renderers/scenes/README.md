# isard-test-scenes

The scenes the renderers' tests draw alike: `isard-wgpu`'s native tests (`renderers/wgpu/tests/native.rs`, through
the page's API) and `isard-metal`'s (`renderers/metal/tests/pictures.rs`, from the scene's layers), and the next
renderer's (Vulkan, #529). Only their data: a scene's center and size, its layers' points, polygons, lines, styles,
the flow's field, the labels and their glyphs, the models' instances, the points picked, and how two pictures are
compared (`color_delta`, `THRESHOLD`, `MAX_DIFF`).

Why a crate: each renderer makes its layers from the same data its own way (wgpu through the page's API, Metal from
`isard-scene`'s layers), so that a scene written once is the same scene in every renderer's test, and a renderer's
test is its own code only. It is a dev-dependency of the renderers, never published nor in an engine's build.

What the renderers compare with is wgpu's output, in `renderers/wgpu/data/native/`: its pictures, its picking's
answers, the model both draw (`ISARD_NATIVE_UPDATE=1 cargo test -p isard-wgpu --test native` writes them).

```sh
cargo test -p isard-wgpu --test native && cargo test -p isard-metal --test pictures
```
