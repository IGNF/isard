# Wind

The wind 10 m above the ground over the whole world through a day, from NOAA's GFS model (its run of 22 October 2026 at
00:00 UTC, every 3 hours to the next midnight, every degree), as particles carried by it (`addFlow` with its `fields`
at their times), their trails colored by its speed, on the globe over OpenFreeMap's Dark style (`basemap:
'osm-dark'`). A clock sets the time (`setTime`): between two of the model's hours, the field goes from one to the
other, the particles going on. The fields are one image (`flowFieldsFromImage`: one under the other, the east component
in red, the north one in green, each scaled to its range); the particles are born in the view and move at the same
speed on screen at any zoom. See [flows](../layers/flows).

The image, `gfs-wind-24h.png` next to the example, was made from the model's GRIB2 files (NOAA's NOMADS, public domain)
with ecCodes: their 10 m wind components every degree, each scaled to a byte.

<LiveExample slug="wind" react height="600px" />

::: code-group

<<< @/../examples/wind/main.ts [TypeScript]

<<< @/../examples/react/wind/main.tsx [React]

:::
