# A WFS followed

The BD TOPO's buildings of Paris asked for tile by tile around the view as it moves (`map.followWfs`), as iTowns'
`WFSSource` does: the tiles the camera comes to requested, those it leaves cancelled, never the whole city at once.
See [a WFS followed](../layers/features#a-wfs-followed).

<LiveExample slug="wfs-tiles" react height="520px" />

<ExampleCalls slug="wfs-tiles" />

::: code-group

<<< @/../examples/wfs-tiles/main.ts [TypeScript]

<<< @/../examples/react/wfs-tiles/main.tsx [React]

<<< @/../examples/python/wfs-tiles.py [Python]

<<< @/../examples/react-native/wfs-tiles/main.tsx [React Native]

<<< @/../examples/element/wfs-tiles/index.html [Web component]

<<< @/../examples/element/wfs-tiles/main.ts [Web component (script)]

:::
