# A map in JSON

The whole map described in one JSON file, `map-description.json`: its scene (the camera, the basemap), its layers (the
communes around Paris read from the Géoplateforme's WFS by URL, their fills colored by an expression of their
population, their outlines), its controls (navigation, scale, the IGN's credits). `GeoMap.create` makes it; the
button brings it to another description (`map.setSpec`: the basemap changed and the communes' opacity, nothing else
made anew), and the description is shown as the map gives it back (`map.toSpec`). See
[A map in one object](../guide/map-description).

<LiveExample slug="map-description" height="520px" />

<ExampleCalls slug="map-description" />

::: code-group

<<< @/../examples/shared/map-description.json [map-description.json]

<<< @/../examples/map-description/main.ts [TypeScript]

<<< @/../examples/react/map-description/main.tsx [React]

<<< @/../examples/python/map-description.py [Python]

<<< @/../examples/react-native/map-description/main.tsx [React Native]

<<< @/../examples/element/map-description/index.html [Web component]

<<< @/../examples/element/map-description/main.ts [Web component (script)]

<<< @/../examples/shared/map-description.ts [Shared]

:::
