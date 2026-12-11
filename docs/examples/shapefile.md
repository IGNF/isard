# A Shapefile

The communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93 (its `.shp`, `.dbf`, `.prj`
and `.cpg`), read by the layers themselves (`{ url, format: 'shapefile' }`, in a worker) and reprojected from its `.prj`, as fills
colored by their population through a ramp, their outlines and their names (in the encoding its `.cpg` names). Drop a Shapefile of your own on the
map, or open it: its zip, or its `.shp` with the parts beside it, added the same way, the view fitted to it; read in
the browser, never sent anywhere. In React, `useSource(shapefile(url))`; in Python, `geopandas.read_file`. See [Files, other
CRSs and formats](../layers/features#files-other-crss-and-formats).

<LiveExample slug="shapefile" height="520px" />

<ExampleCalls slug="shapefile" />

::: code-group

<<< @/../examples/shapefile/main.ts [TypeScript]

<<< @/../examples/react/shapefile/main.tsx [React]

<<< @/../examples/python/shapefile.py [Python]

<<< @/../examples/react-native/shapefile/main.tsx [React Native]

<<< @/../examples/element/shapefile/index.html [Web component]

<<< @/../examples/element/shapefile/main.ts [Web component (script)]

:::
