# Elevations from DTED

The Mont Blanc's relief is read from a DTED level 1 cell: a `.dt1` file of 1201 × 1201 posts, 3″ apart, over its
degree (6° to 7° E, 45° to 46° N; MIL-PRF-89020). The cell is composed over the worldwide Terrain Tiles
(`terrain.sources`): within its degree its heights are drawn, beyond it the tiles'. The cell is read whole on first
use, and the engine's tiles are sampled from it. A file dropped on the page takes `format: 'dted'` with its `blob:`
URL. The cell was made from the Copernicus DEM GLO-30 and is credited through the source's `attribution`. See
[Relief](../guide/basemaps#relief).

<LiveExample slug="dted" react height="520px" />

<ExampleCalls slug="dted" />

::: code-group

<<< @/../examples/dted/main.ts [TypeScript]

<<< @/../examples/react/dted/main.tsx [React]

<<< @/../examples/python/dted.py [Python]

<<< @/../examples/react-native/dted/main.tsx [React Native]

<<< @/../examples/element/dted/index.html [Web component]

<<< @/../examples/element/dted/main.ts [Web component (script)]

<<< @/../examples/shared/dted.ts [Shared]

:::
