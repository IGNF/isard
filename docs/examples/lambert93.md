# Lambert-93 data

Data in another projection on a Web Mercator map: the Géoplateforme's PLAN IGN as served in its Lambert-93 tile
matrix set (`2154_10cm_6_20`), reprojected by the map's workers over OpenFreeMap's basemap (or the same map in its Web
Mercator grid, to compare: the two match to a twentieth of a pixel); the arrondissements of Paris from the WFS in
EPSG:2154, reprojected by the layer since the collection names its CRS; a GPX file, a boat trip down the Seine with
its bridges, read by the layers (`{ url, format: 'gpx' }`). Lambert-93's kilometric grid over it (`addCrsGrid`), the pointer's coordinates in
Lambert-93 (a click copies them), the compass facing its grid north. Web Mercator's grid beside it and Lambert-93's
rectangle shaded (`footprint`): the two grids part away from Paris, the rectangle bends. The map itself can be drawn
flat in Lambert-93 (`map.setProjection('EPSG:2154')`), its kilometric grid then square and Web Mercator's fanned out,
or on the globe (`'globe'`). See [Projections](../guide/projections).

<LiveExample slug="lambert93" height="520px" />

<ExampleCalls slug="lambert93" />

::: code-group

<<< @/../examples/lambert93/main.ts [TypeScript]

<<< @/../examples/react/lambert93/main.tsx [React]

<<< @/../examples/python/lambert93.py [Python]

<<< @/../examples/react-native/lambert93/main.tsx [React Native]

<<< @/../examples/element/lambert93/index.html [Web component]

<<< @/../examples/element/lambert93/main.ts [Web component (script)]

:::
