# Inside a shopping mall

Westfield Les 4 Temps at La Défense, inside: its shops, corridors, walls and pillars as OpenStreetMap maps them
indoors (`indoor=*`, a `level` each), raised as geometry with `addExtrusions` over the city's vector map. One floor at
a time, each shop's floor colored by what it sells, its walls along its outline and its name over it (`addSymbols`),
or all five floors stacked apart; a click on a shop tells what it is. The floor shown changes the layers' style
(`setStyle`: where each feature stands and how high it rises) and filter (`setFilter`), and the camera eases to the
stack.

The data, `les-4-temps.geojson` next to the example, comes from OpenStreetMap (© OpenStreetMap contributors, ODbL):
the shopping floors (levels -2 to 2), each floor's plate drawn around its shops and corridors, each shop's walls a
band along its outline. The features' style is in `indoor.ts`, shared by the two versions.

<LiveExample slug="mall" react height="560px" />

::: code-group

<<< @/../examples/mall/main.ts [TypeScript]

<<< @/../examples/react/mall/main.tsx [React]

<<< @/../examples/mall/indoor.ts [indoor.ts]

:::
