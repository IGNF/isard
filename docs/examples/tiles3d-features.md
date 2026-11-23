# 3D Tiles features

A city of blocks from the 3D Tiles samples (Cesium's, b3dm with batch tables): click one, its properties come from
its tile's batch table (`pickFeature` on a 3D Tiles layer; in 3D Tiles 1.1, the property tables of
`EXT_structural_metadata`, as the IGN's Bâtiments 3D give their BD TOPO attributes). The color tints the layer
(`setStyle({ color })`); **By height** colors each building by its height instead, a thematic map
(`setStyle({ featureColor })`).

<LiveExample slug="tiles3d-features" height="520px" />

<ExampleCalls slug="tiles3d-features" />

::: code-group

<<< @/../examples/tiles3d-features/main.ts [TypeScript]

<<< @/../examples/react/tiles3d-features/main.tsx [React]

<<< @/../examples/python/tiles3d-features.py [Python]

<<< @/../examples/react-native/tiles3d-features/main.tsx [React Native]

<<< @/../examples/element/tiles3d-features/index.html [Web component]

<<< @/../examples/element/tiles3d-features/main.ts [Web component (script)]

:::
