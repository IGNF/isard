# Wind in the streets

The wind through the streets of Paris around the Louvre, as particles at street level between the buildings of
OpenFreeMap's Liberty style drawn as geometry (`vectorTiles().streetWind`): the air goes round the blocks and faster
through the narrow streets, slowed in front of the walls, the particles hidden by the buildings in front of them. The
flow round the buildings' footprints is a potential flow computed in a worker; the wind far away is NOAA's GFS model's
at the map's center (`windAt` over its GRIB2 file, read by `map.readGrids`), at the hour a clock sets: as the model's
wind turns, the streets' flow turns with it at once (`setWind`, nothing computed again). See
[flows](../layers/flows#in-a-city-s-streets).

<LiveExample slug="wind-streets" react height="600px" />

<ExampleCalls slug="wind-streets" />

::: code-group

<<< @/../examples/wind-streets/main.ts [TypeScript]

<<< @/../examples/react/wind-streets/main.tsx [React]

<<< @/../examples/python/wind-streets.py [Python]

<<< @/../examples/react-native/wind-streets/main.tsx [React Native]

<<< @/../examples/element/wind-streets/index.html [Web component]

<<< @/../examples/element/wind-streets/main.ts [Web component (script)]

:::
