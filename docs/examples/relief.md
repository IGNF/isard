# Relief and a ground shader

The IGN relief (RGE ALTI, `terrain: { model: 'ign' }`) and PLAN.IGN under the Mont Blanc with a sky and fog, and a fragment shader of the page drawn over the ground: rings every 500 m around the cursor, two pixels wide at any zoom, lying on the mountains like the basemap.

<LiveExample slug="relief" react height="520px" />

<ExampleCalls slug="relief" />

::: code-group

<<< @/../examples/relief/main.ts [TypeScript]

<<< @/../examples/react/relief/main.tsx [React]

<<< @/../examples/python/relief.py [Python]

<<< @/../examples/react-native/relief/main.tsx [React Native]

<<< @/../examples/element/relief/index.html [Web component]

<<< @/../examples/element/relief/main.ts [Web component (script)]

:::
