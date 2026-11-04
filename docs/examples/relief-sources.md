# A relief of several sources

The Mont Blanc on the border of France, Italy and Switzerland, its relief composed of several sources
(`terrain: { sources }`), each laid over those before it in the tiles of the relief:

- **IGN alone**: the IGN's RGE ALTI has altitudes in France only; beyond the border, the ground falls flat.
- **Composed**: the worldwide Terrain Tiles first, the IGN's model over them where it has altitudes.
- **A pit dug**: a constant `height` of 250 m subtracted within a polygon (`mode: 'subtract'`, `mask`), in the
  plain of the Arve at Le Fayet.

The Sentinel-2 image draped over the ground, and `elevationAt`, follow the composed surface. See
[A relief of several sources](../guide/basemaps#a-relief-of-several-sources).

<LiveExample slug="relief-sources" react height="560px" />

<ExampleCalls slug="relief-sources" />

::: code-group

<<< @/../examples/relief-sources/main.ts [TypeScript]

<<< @/../examples/react/relief-sources/main.tsx [React]

<<< @/../examples/python/relief-sources.py [Python]

<<< @/../examples/react-native/relief-sources/main.tsx [React Native]

<<< @/../examples/shared/relief-sources.ts [shared/relief-sources.ts]

<<< @/../examples/element/relief-sources/index.html [Web component]

<<< @/../examples/element/relief-sources/main.ts [Web component (script)]

:::
