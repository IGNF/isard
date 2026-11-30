# Positions in MGRS

Positions as defence and civil security teams give them: the MGRS grid over the map (`map.addMgrsGrid`), its 100 km
squares named far out, its 10 km and 1 km lines labelled with their kilometres closer in; the pointer's position in MGRS
at the bottom (a click copies it); the search box reading one, `31U DQ 48252 11954`, as well as a place's name; a
position read with `fromMgrs` and written with `toMgrs`, a blurred circle glowing around it (`blur`). See [MGRS and UTM](../guide/mgrs).

<LiveExample slug="mgrs" height="520px" />

<ExampleCalls slug="mgrs" />

::: code-group

<<< @/../examples/mgrs/main.ts [TypeScript]

<<< @/../examples/react/mgrs/main.tsx [React]

<<< @/../examples/python/mgrs.py [Python]

<<< @/../examples/react-native/mgrs/main.tsx [React Native]

<<< @/../examples/element/mgrs/index.html [Web component]

<<< @/../examples/element/mgrs/main.ts [Web component (script)]

<<< @/../examples/shared/mgrs.ts [Shared]

:::
