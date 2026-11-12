"""Tiles carried in MBTiles files (#267): Briançon's area as PLAN IGN's images or as OpenFreeMap's vector tiles, each
file (a SQLite database) read in place by range requests (`add_mbtiles`), the pages its tiles need only: the images in
the page, the vector tiles in the map's workers. KIND picks the file."""

from isard_map import Map

FILES = {
    "images": "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-plan-ign.mbtiles",
    "vector": "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-openfreemap.mbtiles",
}
KIND = "images"  # or "vector"

m = Map(center=(6.643, 44.899), zoom=13.4, basemap="none", projection="mercator")
m.js.add_mbtiles(url=FILES[KIND])
m
