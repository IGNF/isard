# The native app

`isard-native` is isard's map in a native window, without a browser, WebGPU or JavaScript: the same engine as in a
page, drawn through wgpu (Metal on macOS, Vulkan on Linux, DirectX 12 on Windows), or on Metal without wgpu
(`--backend metal`, macOS and iOS). It is the proof that the engine stands without a browser, a base for a desktop or
an embedded host, and a way to compare the engine's frames natively with the same map in Chrome.

It depends on the Rust crates only: the TypeScript SDK is not involved, and it needs neither Bun nor wasm-bindgen.

## Run it

```sh
cargo run --release -p isard-native                    # Grenoble, the orthophotos
cargo run --release -p isard-native -- --basemap plan  # PLAN IGN instead
cargo run --release -p isard-native -- --backend metal # on Metal without wgpu (macOS)
cargo run --release -p isard-native -- --center 3.0635,50.6366 --zoom 17 --pitch 55 \
  --tiles3d https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json   # Lille's photomesh
cargo run --release -p isard-native -- --help
```

A Mac application: `bun run app:macos` makes `target/dist/isard.app` and its disk image. On iOS, `bun run native:ios`
runs it in the simulator.

## What it shows

Public data, no key: the IGN's relief (RGE ALTI, raised by the French geoid), the orthophotos or PLAN IGN, the
buildings in 3D from OpenFreeMap's vector tiles, the sun of a summer evening and their shadows (N: the night), the
places named, and 3D Tiles on demand (`--tiles3d`, Draco, KTX2 and splats included). The gestures and the camera's
moves are the page's: drag to pan, right-drag to turn and tilt, scroll or pinch to zoom. What is under the pointer is
picked as the page picks it, on both backends: the feature hovered and the one clicked printed with their layer and
properties (`--pick X,Y` with `--screenshot` prints the one at a point).

On wgpu and on Metal it draws the same picture (Lille's photomesh 0.00 % of the pixels apart). `--profile` prints the
frame times of the moves `bun run profile` makes in a page, to compare the two.

It also shows, on demand, models, point clouds, photos and videos thrown onto the scene, panoramas, the wind, NITF
images, trees and street lamps, military symbols and tactical graphics: `--help` lists the options, and
[its README](https://github.com/IGNF/isard/tree/main/apps/native) gives examples.

## What is not native yet

WebXR's immersive views, the custom layers a page draws on its own `GPUDevice`, and images fed from a canvas. The
application itself draws of a MapLibre style its buildings and its labels only, over a raster basemap. The details, the
measures against Chrome and how it is built: [its README](https://github.com/IGNF/isard/tree/main/apps/native#what-is-not-native-yet).
Drawing isard's scene from another engine: [the host contract](../contribute/host-contract).
