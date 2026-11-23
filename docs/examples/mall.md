# Inside a shopping mall

Westfield Les 4 Temps at La Défense, its five floors stacked as they stand, as OpenStreetMap maps them indoors
(`indoor=*`, a `level` each): the shops colored by what they sell and their walls, the corridors, the escalators and
stairs climbing from floor to floor, the lifts through the floors, the toilets, the information desks and the
entrances, raised as geometry with `addExtrusions` over the city's vector map, and named at their floor with
`addSymbols` and its `height`. Each floor, the walls and the names can be hidden to look inside (`setFilter`); a click
tells what is there.

The data, `les-4-temps.geojson` next to the example, comes from OpenStreetMap (© OpenStreetMap contributors, ODbL):
the shopping floors (levels -2 to 2), each floor's plate drawn around its shops and corridors, each shop's walls a
band along its outline, each escalator and staircase cut into steps between its two floors. The features' style is in
`indoor.ts`, shared by the TypeScript, React, React Native and web component versions; the Python one computes it
into the features' properties.

<LiveExample slug="mall" height="600px" />

<ExampleCalls slug="mall" />

::: code-group

<<< @/../examples/mall/main.ts [TypeScript]

<<< @/../examples/react/mall/main.tsx [React]

<<< @/../examples/python/mall.py [Python]

<<< @/../examples/react-native/mall/main.tsx [React Native]

<<< @/../examples/mall/indoor.ts [indoor.ts]

<<< @/../examples/element/mall/index.html [Web component]

<<< @/../examples/element/mall/main.ts [Web component (script)]

:::
