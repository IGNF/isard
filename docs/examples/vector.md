# Vector basemaps

OpenFreeMap's styles (Positron, OSM Liberty, OSM Bright) drawn from its vector tiles of OpenStreetMap data in workers, and a subset of the data on its own layer, restyled: rivers and water areas in a strong blue. Or the style's own water layers drawn as geometry (`vectors()`): sharp at any zoom, recolored at run time, a river picked by a click.

<LiveExample slug="vector" react height="520px" />

<ExampleCalls slug="vector" />

In React, the water drawn as geometry is a `<VectorGeometry>`.

::: code-group

<<< @/../examples/vector/main.ts [TypeScript]

<<< @/../examples/react/vector/main.tsx [React]

<<< @/../examples/python/vector.py [Python]

<<< @/../examples/react-native/vector/main.tsx [React Native]

<<< @/../examples/element/vector/index.html [Web component]

<<< @/../examples/element/vector/main.ts [Web component (script)]

:::
