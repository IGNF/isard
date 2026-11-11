"""Tiles carried in an MBTiles file (#267): Briançon's area as PLAN IGN's images, the file (a SQLite database) read in
place by range requests in the page (`add_mbtiles`), the pages its tiles need only; OpenFreeMap's vector tiles of the
same area in another file: m.js.add_mbtiles(url=VECTOR)."""

from isard_map import Map

IMAGES = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-plan-ign.mbtiles"
VECTOR = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-openfreemap.mbtiles"

m = Map(center=(6.643, 44.899), zoom=13.4, basemap="none", projection="mercator")
m.js.add_mbtiles(url=IMAGES)
m
