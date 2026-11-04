# Gaussian splats

A grain elevator in Victoria (Australia) and the field around it, captured as 2.8 million Gaussian splats in 3D Tiles:
glTF `KHR_gaussian_splatting`, the splats compressed in SPZ, cut in seven levels of detail. `addTiles3d` reads it as
other 3D Tiles: the tiles of the view's detail, their SPZ streams inflated and decoded in the workers, each tile's
splats sorted back to front as the view turns and blended over the rest of the scene. The panel counts the splats
drawn (`stats().splats`).

The sample of the 3DGS plugin of 3d-tiles-renderer (William Liu, Apache-2.0). See
[Gaussian splats](../layers/tiles3d#gaussian-splats).

<LiveExample slug="splats" react height="560px" />

<ExampleCalls slug="splats" />

::: code-group

<<< @/../examples/splats/main.ts [TypeScript]

<<< @/../examples/react/splats/main.tsx [React]

<<< @/../examples/python/splats.py [Python]

<<< @/../examples/react-native/splats/main.tsx [React Native]

<<< @/../examples/shared/splats.ts [shared/splats.ts]

<<< @/../examples/element/splats/index.html [Web component]

<<< @/../examples/element/splats/main.ts [Web component (script)]

:::
