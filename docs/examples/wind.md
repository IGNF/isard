# Wind

The wind 10 m above the ground over the whole world through a day, from NOAA's GFS model's own file (its run of 22
October 2026 at 00:00 UTC, every 6 hours to the next midnight, every degree, in GRIB2) read in a worker
(`map.readGrids`), its components paired by time (`windFields`), as particles carried by it (`addFlow` with its
`fields`), their trails colored by its speed, on the globe over OpenFreeMap's Dark style (`basemap: 'osm-dark'`). A
clock sets the time (`setTime`): between two of the model's hours, the field goes from one to the other, the particles
going on. See [flows](../layers/flows).

The file, `gfs-wind-10m.grib2` next to the example (790 KB), is the model's own (NOAA's NOMADS, public domain): its
10 m wind components at 0, 6, 12, 18 and 24 hours, packed as the model packs them.

<LiveExample slug="wind" react height="600px" />

<ExampleCalls slug="wind" />

::: code-group

<<< @/../examples/wind/main.ts [TypeScript]

<<< @/../examples/react/wind/main.tsx [React]

<<< @/../examples/python/wind.py [Python]

<<< @/../examples/react-native/wind/main.tsx [React Native]

<<< @/../examples/element/wind/index.html [Web component]

<<< @/../examples/element/wind/main.ts [Web component (script)]

:::
