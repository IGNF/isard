# OGC API - Features

The vineyards of Rhineland-Palatinate from an OGC API - Features service (ldproxy's demonstration). The wine region
chosen asks the service for its vineyards only: the server filters them by a CQL2 filter (Part 3,
`region = 'Mosel'`), and `ogcFeatures` follows the pages of the answer by their `next` links. They are drawn as fills
and outlines; a vineyard clicked gives its properties. In Python, `ogc_features` gives the same as a GeoDataFrame. See
[OGC APIs](../guide/ogcapi).

<LiveExample slug="ogc-features" react height="520px" />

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
