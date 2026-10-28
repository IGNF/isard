"""Mars: a map of another body with an atmosphere. The globe takes Mars's radius and its thin dusty halo, the Viking
colour mosaic (MDIM 2.1) comes from NASA's Mars Trek in longitudes and latitudes, reprojected by the workers into Web
Mercator tiles; its relief is MOLA's terrain model, from Trek too (`terrain=True` on Mars). Famous sites as circles and
labels; two pitched views over the relief, Olympus Mons and Valles Marineris. A click flies to the point."""

import geopandas as gpd
from isard_map import Map, prop
from shapely.geometry import Point

VIEWS = {
    # From the south, the volcano 21 km high and 600 km wide over the plains, its caldera at the top
    "olympus-mons": {"center": (-133.6, 15.6), "zoom": 6.3, "pitch": 66, "bearing": 0},
    # Down the canyons from the west, some 7 km deep: Tithonium and Ius Chasmata, out of Noctis Labyrinthus
    "valles-marineris": {"center": (-80, -6.5), "zoom": 6.6, "pitch": 70, "bearing": 100},
}

# Tharsis and Valles Marineris, the whole globe; MOLA's model, credited by the map
m = Map(body="mars", center=(-80, 0), zoom=1.2, max_pitch=75, terrain=True)
# A view over the relief: m.fly_to(**VIEWS["olympus-mons"], duration=5000)

# The global mosaic, 232 m per pixel: levels 0 to 7 of an equirectangular grid
m.add(
    "raster",
    url="https://trek.nasa.gov/tiles/Mars/EQ/Mars_Viking_MDIM21_ClrMosaic_global_232m/1.0.0/default/default028mm/{z}/{y}/{x}.jpg",
    grid="equirectangular",
    max_zoom=7,
    attribution='<a href="https://trek.nasa.gov/mars/">NASA Mars Trek</a>: Viking MDIM 2.1 colour mosaic, NASA/JPL-Caltech/USGS',
)

# Planetocentric latitudes, longitudes east from -180 to 180 (those of the mosaic), and on which side the label goes
PLACES = [
    ("Olympus Mons", -133.8, 18.65, True),
    ("Valles Marineris", -59.2, -13.9, False),
    ("Curiosity, Gale crater", 137.44, -4.59, False),
    ("Perseverance, Jezero", 77.45, 18.44, False),
    ("Hellas Planitia", 70.5, -42.4, False),
    ("Viking 1", -47.95, 22.27, False),
]
sites = gpd.GeoDataFrame(
    {
        "name": [name for name, *_ in PLACES],
        "anchor": ["right" if west else "left" for *_, west in PLACES],
        "offset": [[-0.6, 0] if west else [0.6, 0] for *_, west in PLACES],
    },
    geometry=[Point(lon, lat) for _, lon, lat, _ in PLACES],
)
m.add_circles(sites, color="#8ce8ff", radius=4, stroke_color="#2a1610", stroke_width=1.5)
m.add(
    "symbols",
    sites,
    text=prop("name"),
    size=12,
    color="#fff",
    halo_color="#2a1610",
    halo_width=1.5,
    anchor=prop("anchor"),
    offset=prop("offset"),
)


def fly(click):
    """A click: a flight there"""
    if click["lon_lat"]:
        m.fly_to(center=click["lon_lat"], zoom=7, pitch=45, duration=4000)


m.on_click(fly)
m
