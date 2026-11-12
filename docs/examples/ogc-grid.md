# Vector tiles in another grid

The vineyards of the Moselle from ldproxy's OGC API - Tiles, its vector tileset in ETRS89 / UTM zone 32N (`AdV_25832`,
the German surveys' tiling) as the source of a style: `ogcSource(url, { tileMatrixSet: 'AdV_25832' })` reads its tile
matrix set, and the map's workers redraw its tiles as Web Mercator ones: each from the tiles of the level of about its
size, every point taken through UTM to longitudes and latitudes, cut to the tile. See [OGC API](../guide/ogcapi#tiles).

<LiveExample slug="ogc-grid" react height="520px" />

<ExampleCalls slug="ogc-grid" />

::: code-group

<<< @/../examples/ogc-grid/main.ts [TypeScript]

<<< @/../examples/react/ogc-grid/main.tsx [React]

<<< @/../examples/python/ogc-grid.py [Python]

<<< @/../examples/react-native/ogc-grid/main.tsx [React Native]

<<< @/../examples/element/ogc-grid/index.html [Web component]

<<< @/../examples/element/ogc-grid/main.ts [Web component (script)]

<<< @/../examples/shared/ogcapi.ts [Shared]

:::
