"""A closed network: the map's requests kept on the network's servers (isard's `setAllowedOrigins`, called in the
page), PLAN IGN's style, sprite and fonts from a folder gathered by `npx isard-assets` (`glyphs`, the style's URL),
its tiles from the Géoplateforme. A raster of OpenStreetMap's tiles, off the network: its requests refused before they
go out (a warning in the page's console)."""

from isard_map import Map

ASSETS = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v7/closed-network/"

m = Map(
    center=(2.3488, 48.8534),
    zoom=15.5,
    projection="mercator",
    basemap="none",
    glyphs=f"{ASSETS}fonts/{{fontstack}}/{{range}}.pbf",
)
# The network's servers: its files' and its tiles' (the page's own is always allowed)
m.module("isard").set_allowed_origins(["https://cdn.jsdelivr.net", "https://data.geopf.fr"])

plan = m.vector_tiles(style=f"{ASSETS}styles/standard.json")
plan.raster()
plan.labels()
# Off the network: refused
m.add_raster(url="https://tile.openstreetmap.org/{z}/{x}/{y}.png", opacity=0.5)
m
