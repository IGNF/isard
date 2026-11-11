# Tiles in MBTiles

Briançon's area, levels 10 to 14, carried in two MBTiles files: PLAN IGN's images, and OpenFreeMap's vector tiles.
An MBTiles file is a SQLite database. `map.addMbtiles` reads it in place: only the pages its tiles need, fetched by
range requests, never the whole file. The images are read in the page; the vector tiles in the map's workers, drawn
with a plain style of their layers. No other basemap: the files are the map. A file dropped on the page reads the same
from its `blob:` URL. See [MBTiles](../layers/rasters#mbtiles).

<LiveExample slug="mbtiles" react height="520px" />

<ExampleCalls slug="mbtiles" />

::: code-group

<<< @/../examples/mbtiles/main.ts [TypeScript]

<<< @/../examples/react/mbtiles/main.tsx [React]

<<< @/../examples/python/mbtiles.py [Python]

<<< @/../examples/react-native/mbtiles/main.tsx [React Native]

<<< @/../examples/element/mbtiles/index.html [Web component]

<<< @/../examples/element/mbtiles/main.ts [Web component (script)]

<<< @/../examples/shared/mbtiles.ts [Shared]

:::
