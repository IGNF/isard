# Trees

The woods of the forest of Fontainebleau as 3D trees over the relief, the vector map to walk through as Mapbox GL's
Standard style shows it: the basemap workers scatter the trees over the style's woods and grass
(`vectorTiles().trees()`), the same ones whenever a tile comes back, and the engine draws them all in one instanced
draw, dense around the view's center and fewer and fewer away from it. Turn and tilt the map, zoom in to walk among
them. See [trees](../guide/basemaps#trees).

<LiveExample slug="trees" react height="520px" />

<ExampleCalls slug="trees" />

In React, the trees are a small component calling `trees()` once the map is there.

::: code-group

<<< @/../examples/trees/main.ts [TypeScript]

<<< @/../examples/react/trees/main.tsx [React]

<<< @/../examples/python/trees.py [Python]

<<< @/../examples/react-native/trees/main.tsx [React Native]

<<< @/../examples/element/trees/index.html [Web component]

<<< @/../examples/element/trees/main.ts [Web component (script)]

:::
