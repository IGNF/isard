# A map in time

The map's clock stepping through the periods, each shown two seconds in turn (`TimeControl`'s `steps`, `play`): the
IGN's orthophotos through the decades over
Marne-la-Vallée, from the fields of the 1950s to Disneyland Paris, opened in 1992, and the town of Val d'Europe around
it. The raster follows the map's time (`RasterOptions.time`): `{time}` in its URL is the layer of the period the time
falls in, and its tiles of the period before stay drawn until those of the new one replace them. The periods are
irregular (no photos of the place between 1965 and 2000): at a speed, 25 years of nothing would come before six
periods in twelve years; stepped, each has its turn. Drag the slider, a notch a period, to go back or forth. See [Time](../guide/time).

<LiveExample slug="time-series" react height="520px" />

<ExampleCalls slug="time-series" />

::: code-group

<<< @/../examples/time-series/main.ts [TypeScript]

<<< @/../examples/react/time-series/main.tsx [React]

<<< @/../examples/python/time-series.py [Python]

<<< @/../examples/react-native/time-series/main.tsx [React Native]

<<< @/../examples/element/time-series/index.html [Web component]

<<< @/../examples/element/time-series/main.ts [Web component (script)]

<<< @/../examples/shared/time-series.ts [The series]

:::
