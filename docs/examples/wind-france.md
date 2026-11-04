# Wind over France

The wind 10 m above the ground over France from Météo-France's AROME model: its run of 24 October 2026 at 15:00 UTC
at 15:00, 18:00 and 21:00, every 0.025° (about 2.5 km), read from its GRIB2 file in a worker (`map.readGrids`) as
particles carried by it (`addFlow` with its `fields`), on OpenFreeMap's Dark style. A clock sets the time (`setTime`):
between two of the model's hours, the field goes from one to the other. AROME covers a box round France; out of its
domain the file's bitmap has no value, and no particle is born there. See [flows](../layers/flows).

The file, `arome-wind-10m.grib2` next to the example (1.7 MB), holds the model's 10 m wind components cut to France
(5.5° W to 10° E, 41° N to 51.5° N, 621 × 421 points) from its open data (Météo-France's SP1 package on data.gouv.fr,
Licence Ouverte), packed by ecCodes with CCSDS as Météo-France packs them (template 5.42: 12 bits, preprocessed,
blocks of 32). The grid module decodes CCSDS itself (CCSDS 121.0-B, as libaec codes it), so the model's own files read
as they come.

<LiveExample slug="wind-france" react height="600px" />

<ExampleCalls slug="wind-france" />

::: code-group

<<< @/../examples/wind-france/main.ts [TypeScript]

<<< @/../examples/react/wind-france/main.tsx [React]

<<< @/../examples/python/wind-france.py [Python]

<<< @/../examples/react-native/wind-france/main.tsx [React Native]

<<< @/../examples/element/wind-france/index.html [Web component]

<<< @/../examples/element/wind-france/main.ts [Web component (script)]

:::
