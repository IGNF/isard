# A polar view

The map drawn flat in a polar stereographic projection (`projection: 'EPSG:3413'`, NSIDC's north): Greenland as the
Arctic's maps draw it, the meridians running to the pole. Its grid in kilometres (`addCrsGrid`) is straight in it; the
pointer's coordinates are given in it, and the compass faces its north. The data stays Web Mercator's: past 85° of
latitude, the pole is left blank. See [A polar view](../guide/projections#a-polar-view).

<LiveExample slug="polar" react height="520px" />

<ExampleCalls slug="polar" />

::: code-group

<<< @/../examples/polar/main.ts [TypeScript]

<<< @/../examples/react/polar/main.tsx [React]

<<< @/../examples/python/polar.py [Python]

<<< @/../examples/react-native/polar/main.tsx [React Native]

<<< @/../examples/element/polar/index.html [Web component]

<<< @/../examples/element/polar/main.ts [Web component (script)]

<<< @/../examples/shared/polar.ts [Shared]

:::
