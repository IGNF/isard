# OGC API - Tiles

Two collections of an OGC API - Tiles service (CubeWerx's demonstration, over Daraa: the OGC's testbed data), each
read from its list of tilesets, its Web Mercator one taken: a mosaic of images, a map tileset, as a raster layer
(`ogcMapTiles`), and the roads, a vector tileset, as the source of a MapLibre style (`ogcSource`) drawn as
geometry. See [OGC APIs](../guide/ogcapi).

<LiveExample slug="ogc-tiles" react height="520px" />

<ExampleCalls slug="ogc-tiles" />

::: code-group

<<< @/../examples/ogc-tiles/main.ts [TypeScript]

<<< @/../examples/react/ogc-tiles/main.tsx [React]

<<< @/../examples/python/ogc-tiles.py [Python]

<<< @/../examples/react-native/ogc-tiles/main.tsx [React Native]

<<< @/../examples/shared/ogcapi.ts [shared/ogcapi.ts]

<<< @/../examples/element/ogc-tiles/index.html [Web component]

<<< @/../examples/element/ogc-tiles/main.ts [Web component (script)]

:::
