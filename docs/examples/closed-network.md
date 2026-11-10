# A closed network

The map's requests kept on the network's servers: `setAllowedOrigins` for the whole page, before the map, PLAN IGN's
style, sprite and fonts from a folder gathered by `npx isard-assets` (`glyphs`, the style's URL), its tiles from the
Géoplateforme. A raster of OpenStreetMap's tiles, off the network, is asked for: its requests are refused before they
go out and reported (`onRefused`), the map drawn without them. Here the folder is served from isard-data (jsDelivr),
standing for the network's file server, and the Géoplateforme stands for its tile server. In the visual tests, a
request of this example to any other origin fails it. See [On a closed network](../guide/closed-network).

<LiveExample slug="closed-network" react height="520px" />

<ExampleCalls slug="closed-network" />

::: code-group

<<< @/../examples/closed-network/main.ts [TypeScript]

<<< @/../examples/react/closed-network/main.tsx [React]

<<< @/../examples/python/closed-network.py [Python]

<<< @/../examples/react-native/closed-network/main.tsx [React Native]

<<< @/../examples/element/closed-network/index.html [Web component]

<<< @/../examples/element/closed-network/main.ts [Web component (script)]

<<< @/../examples/shared/closed-network.ts [Shared]

:::
