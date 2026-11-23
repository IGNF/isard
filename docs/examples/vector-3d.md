# A 3D vector map

Paris from OpenFreeMap's Liberty style, all of it drawn as geometry, as Mapbox GL's Standard style shows a city: its
fills and lines sharp at any zoom and pitch, its buildings raised from the style's `fill-extrusion` layer with roofs
generated from their outlines, lit by the side they face (`vectors({ roofs: 'generated' })`), the trees of its parks
and woods (`trees()`), street lamps and street furniture as 3D models (`lamps()`, `furniture()`), their shadows on a summer evening (`sun`),
its labels over them (`labels()`). A click
picks a building, a road or a park and names its style layer. See [vector tiles as geometry](../guide/basemaps#vector-tiles-of-your-own-style).

<LiveExample slug="vector-3d" height="560px" />

<ExampleCalls slug="vector-3d" />

In React, the city is a `<VectorGeometry>`; the trees and the labels a small component calling them once the map is
there.

::: code-group

<<< @/../examples/vector-3d/main.ts [TypeScript]

<<< @/../examples/react/vector-3d/main.tsx [React]

<<< @/../examples/python/vector-3d.py [Python]

<<< @/../examples/react-native/vector-3d/main.tsx [React Native]

<<< @/../examples/element/vector-3d/index.html [Web component]

<<< @/../examples/element/vector-3d/main.ts [Web component (script)]

:::
