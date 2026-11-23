# The globe

The IGN's orthophotos (Géoplateforme) on a sphere among the stars, turning slowly until the map is touched. A click flies to the point
along van Wijk and Nuij's path (MapLibre's `flyTo`), the sphere blending into Web Mercator between zooms 5 and 7 (later under a tilted camera). The arrows go to the Moon and Mars, each a new map in the same element: the body is set when a map is created.

<LiveExample slug="globe" height="520px" />

<ExampleCalls slug="globe" />

::: code-group

<<< @/../examples/globe/main.ts [TypeScript]

<<< @/../examples/react/globe/main.tsx [React]

<<< @/../examples/python/globe.py [Python]

<<< @/../examples/react-native/globe/main.tsx [React Native]

<<< @/../examples/element/globe/index.html [Web component]

<<< @/../examples/element/globe/main.ts [Web component (script)]

:::
