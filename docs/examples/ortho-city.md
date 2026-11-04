# An ortho on the city's roofs

The IGN's orthophotos draped on the roofs of the buildings of a vector basemap (OpenFreeMap's Liberty, drawn as
geometry by `vectors()`) around the Louvre. The orthophotos are a raster layer off the ground (`ground: false`: its
tiles load as the ground's would, drawn on the buildings only), laid on the buildings by their `drape`: each point of a
face takes the photo's color where it stands, whatever its height. **Roofs** lays it on the faces looking up, **All
faces** on the walls too (the photos stretched down them), **None** takes it away (`setDrape`).

The same `drape` lays a raster on extrusions (`addExtrusions`, `vectorTiles().extrusions()`: the BD TOPO's buildings)
and on 3D Tiles ([An ortho on the roofs](./ortho-roofs)). The BD ORTHO is not a true ortho: away from the centre of
its photos, the tall buildings lean, and the edges of their roofs catch some of their walls and the street. See
[Buildings](../layers/buildings#rasters-draped-on-the-roofs).

<LiveExample slug="ortho-city" react height="560px" />

<ExampleCalls slug="ortho-city" />

::: code-group

<<< @/../examples/ortho-city/main.ts [TypeScript]

<<< @/../examples/react/ortho-city/main.tsx [React]

<<< @/../examples/python/ortho-city.py [Python]

<<< @/../examples/react-native/ortho-city/main.tsx [React Native]

<<< @/../examples/element/ortho-city/index.html [Web component]

<<< @/../examples/element/ortho-city/main.ts [Web component (script)]

:::
