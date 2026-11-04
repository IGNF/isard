# Paris by night

The 3D vector map of OpenFreeMap's Liberty style (`vectors()`, `trees()`, `labels()`) once the sun has set: the scene
in the blue of the night, the windows of the buildings lit floor by floor (the same ones from frame to frame), the
streets glowing, the labels over them. The night falls by itself as the sun sets (`setSun` with a date, or the `sun`
option), or `night` sets it by hand; a clock goes through the day (its hour hand dragged, or the day let run). See [sun and shadows](../guide/basemaps#sun-and-shadows).

<LiveExample slug="vector-night" react height="560px" />

<ExampleCalls slug="vector-night" />

::: code-group

<<< @/../examples/vector-night/main.ts [TypeScript]

<<< @/../examples/react/vector-night/main.tsx [React]

<<< @/../examples/python/vector-night.py [Python]

<<< @/../examples/react-native/vector-night/main.tsx [React Native]

<<< @/../examples/element/vector-night/index.html [Web component]

<<< @/../examples/element/vector-night/main.ts [Web component (script)]

:::
