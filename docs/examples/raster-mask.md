# A raster within an area

A raster layer shown within polygons only, or outside them (`RasterOptions.mask`): around Saint-Malo and the mouth of
the Rance, the coastal chart of the SHOM and the IGN at sea, over the IGN's orthophotos the land keeps. The polygons are
the communes of the coast (ADMIN EXPRESS, from the Géoplateforme's WFS), whose outlines follow it; the chart is masked
outside them, its edge sharp at any zoom, and its tiles wholly on land are not fetched. The button turns the mask over
(`setMask`): the chart on the land. Two others take the mask from data on the map instead: the water of OpenFreeMap's
vector tiles (`mask: { vectorTiles, layer: 'water' }`), or the land by its altitudes, a metre above the sea and up, from
a raster layer of Terrarium tiles that is not shown (`mask: { raster, range: [1, 9000] }`).

<LiveExample slug="raster-mask" height="520px" />

<ExampleCalls slug="raster-mask" />

::: code-group

<<< @/../examples/raster-mask/main.ts [TypeScript]

<<< @/../examples/react/raster-mask/main.tsx [React]

<<< @/../examples/python/raster-mask.py [Python]

<<< @/../examples/element/raster-mask/index.html [Web component]

<<< @/../examples/element/raster-mask/main.ts [Web component (script)]

:::
