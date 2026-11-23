# Bâtiments 3D

The IGN's buildings of France in 3D (a beta, 3D Tiles 1.1): their roofs as they stand, from the BD TOPO and the
LiDAR HD, over OpenFreeMap's Liberty style, its ground, streets and water as images draped over the IGN relief
(`raster()`: the light way under 3D buildings), its streets also as geometry, to glow at night; in place of its raised
buildings where they have some (`vectors({ layers, buildings3d: batiments3d() })`: the style's buildings kept
elsewhere), with its trees, street lamps, furniture and labels hidden behind them. The relief because the buildings'
heights are altitudes. A building
clicked gives its BD TOPO attributes (`pickFeature` on `layer.buildings3d`): its use, height, storeys, dwellings, its
id in the national building register (RNB). At noon by day; **Night** lights the streets and the lamps. The labels
leave out the shops (the style's points of interest, `labels({ layers })`). The camera tilts up to the
horizon (`maxPitch: 85`).

The data is a beta of the IGN, shown here to test implementations: its server answers isard's documentation and the
IGN's sites only.

<LiveExample slug="batiments-3d" height="560px" />

<ExampleCalls slug="batiments-3d" />

::: code-group

<<< @/../examples/batiments-3d/main.ts [TypeScript]

<<< @/../examples/react/batiments-3d/main.tsx [React]

<<< @/../examples/python/batiments-3d.py [Python]

<<< @/../examples/react-native/batiments-3d/main.tsx [React Native]

<<< @/../examples/element/batiments-3d/index.html [Web component]

<<< @/../examples/element/batiments-3d/main.ts [Web component (script)]

:::
