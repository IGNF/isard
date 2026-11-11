# Airspace volumes

Volumes between a floor and a ceiling over Grenoble (`map.addVolumes`). The areas are made up for the example; they are
not the published airspace.

- A control zone from the ground (SFC) to 1500 m above the sea.
- A terminal area above it, up to FL 115 (`flightLevel(115)`).
- A restricted area: a circle of 6 km round the Croix de Chamrousse (a point with a `radius`).
- A low-flying corridor up the Grésivaudan, 150 to 600 m above the ground (a line with a `width`).

The volumes are translucent, and hidden by the mountains where they stand before them. A radar's range rings
(`rangeRings`) are drawn on the ground. A flight in space (`addLines` with `altitudeReference: 'sea'`) is tested against
the volumes (`along`), and the panel lists the stretches it spends in each. The volume under the pointer is picked and
described. See [Volumes](../layers/volumes).

<LiveExample slug="airspace" react height="560px" />

<ExampleCalls slug="airspace" />

::: code-group

<<< @/../examples/airspace/main.ts [TypeScript]

<<< @/../examples/react/airspace/main.tsx [React]

<<< @/../examples/python/airspace.py [Python]

<<< @/../examples/react-native/airspace/main.tsx [React Native]

<<< @/../examples/element/airspace/index.html [Web component]

<<< @/../examples/element/airspace/main.ts [Web component (script)]

<<< @/../examples/shared/airspace.ts [Shared]

:::
