# Bâtiments 3D

The IGN's buildings of France in 3D (a beta, 3D Tiles 1.1): their roofs as they stand, from the BD TOPO and the
LiDAR HD, over the 3D vector map of OpenFreeMap's Liberty style in place of its raised buildings (`vectors` without its
`fill-extrusion` layers, `addTiles3d(batiments3d())`), with its trees, street lamps, furniture and labels hidden
behind them (`occluded`), all of it on the IGN relief: the buildings' heights are altitudes. A building clicked gives its BD TOPO attributes (`pickFeature`): its use, height, storeys,
dwellings, its id in the national building register (RNB). **Night** lights the streets and the lamps.

The data is a beta of the IGN, shown here to test implementations: its server answers isard's documentation and the
IGN's sites only.

<LiveExample slug="batiments-3d" react height="560px" />

::: code-group

<<< @/../examples/batiments-3d/main.ts [TypeScript]

<<< @/../examples/react/batiments-3d/main.tsx [React]

:::
