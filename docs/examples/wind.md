# Wind

The wind 10 m above the ground over the whole world, from NOAA's GFS model (22 October 2026 at 00:00 UTC, every half
degree), as particles carried by it (`addFlow`), their trails colored by its speed, on the globe over OpenFreeMap's
Dark style (`basemap: 'osm-dark'`). The field is an image read once (`flowFieldFromImage`: the east component in red,
the north one in green, each scaled to its range); the particles are born in the view and move at the same speed on
screen at any zoom. See [flows](../layers/flows).

The image, `gfs-wind.png` next to the example, was made from the model's GRIB2 file (NOAA's NOMADS, public domain)
with ecCodes: its 10 m wind components every half degree, each scaled to a byte.

<LiveExample slug="wind" react height="560px" />

::: code-group

<<< @/../examples/wind/main.ts [TypeScript]

<<< @/../examples/react/wind/main.tsx [React]

:::
