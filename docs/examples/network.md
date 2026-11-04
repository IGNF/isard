# Travel times on hover

The streets of the IGN's BD TOPO around Saint-Mandé (Géoplateforme WFS) as a network layer, over PLAN.IGN. At every move the walking time from the cursor to every node is worked out in the page (a Dijkstra over a few thousand nodes, well under a millisecond) and handed to the map in one call, drawn by the frame of the move.

<LiveExample slug="network" react height="520px" />

<ExampleCalls slug="network" />

::: code-group

<<< @/../examples/network/main.ts [TypeScript]

<<< @/../examples/react/network/main.tsx [React]

<<< @/../examples/python/network.py [Python]

<<< @/../examples/react-native/network/main.tsx [React Native]

<<< @/../examples/element/network/index.html [Web component]

<<< @/../examples/element/network/main.ts [Web component (script)]

:::
