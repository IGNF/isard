# OGC API - Features

The municipalities of a district of North Rhine-Westphalia from an OGC API - Features service (the Land's cadastre,
Geobasis NRW, open data). The district chosen asks the service for its municipalities only: the server filters them by
a CQL2 filter (Part 3, `art = 'Gemeinde' AND ueboname = 'Kleve'`), and `ogcFeatures` follows the pages of the answer by
their `next` links. They are drawn as fills and outlines; a municipality clicked gives its properties. In Python, `ogc_features` gives the same as a GeoDataFrame. See
[OGC APIs](../guide/ogcapi).

<LiveExample slug="ogc-features" height="520px" />

<ExampleCalls slug="ogc-features" />

::: code-group

<<< @/../examples/ogc-features/main.ts [TypeScript]

<<< @/../examples/react/ogc-features/main.tsx [React]

<<< @/../examples/python/ogc-features.py [Python]

<<< @/../examples/react-native/ogc-features/main.tsx [React Native]

<<< @/../examples/shared/ogcapi.ts [shared/ogcapi.ts]

<<< @/../examples/element/ogc-features/index.html [Web component]

<<< @/../examples/element/ogc-features/main.ts [Web component (script)]

:::
