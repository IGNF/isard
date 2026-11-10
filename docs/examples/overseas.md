# Overseas in UTM

A French overseas territory drawn flat in its own grid, a UTM zone on GRS 80, as the IGN maps it and as iTowns'
`PlanarView` draws it (`projection: 'EPSG:5490'`, the Antilles' UTM 20 N; French Guiana's, Réunion's, Mayotte's):
PLAN IGN over the IGN's relief, the grid's kilometres square (`addCrsGrid`), the pointer's coordinates in it
(`CoordinatesControl`), the compass facing its north. Another territory, another page (`?territory=reunion`): the map
made in its projection. See [A flat view in a UTM zone](../guide/projections#a-flat-view-in-a-utm-zone).

<LiveExample slug="overseas" react height="520px" />

<ExampleCalls slug="overseas" />

::: code-group

<<< @/../examples/overseas/main.ts [TypeScript]

<<< @/../examples/react/overseas/main.tsx [React]

<<< @/../examples/python/overseas.py [Python]

<<< @/../examples/react-native/overseas/main.tsx [React Native]

<<< @/../examples/element/overseas/index.html [Web component]

<<< @/../examples/element/overseas/main.ts [Web component (script)]

<<< @/../examples/shared/overseas.ts [Shared]

:::
