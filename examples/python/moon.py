"""The Moon: NASA's LRO mosaic on its relief, the Apollo landing sites marked and named."""

import geopandas as gpd
from isard_map import Map, prop
from shapely.geometry import Point

LANDINGS = [
    ("Apollo 11", 23.473, 0.674, False),
    ("Apollo 12", -23.422, -3.012, True),
    ("Apollo 14", -17.471, -3.645, False),
    ("Apollo 15", 3.634, 26.132, False),
    ("Apollo 16", 15.5, -8.973, False),
    ("Apollo 17", 30.772, 20.191, False),
]
sites = gpd.GeoDataFrame(
    {
        "name": [name for name, *_ in LANDINGS],
        # The label on the side away from its neighbour
        "anchor": ["right" if west else "left" for *_, west in LANDINGS],
        "offset": [[-0.6, 0] if west else [0.6, 0] for *_, west in LANDINGS],
    },
    geometry=[Point(lon, lat) for _, lon, lat, _ in LANDINGS],
)

m = Map(body="moon", center=(5, 0), zoom=1.2, max_pitch=75, terrain=True)
m.add(
    "raster",
    url="https://trek.nasa.gov/tiles/Moon/EQ/LRO_WAC_Mosaic_Global_303ppd_v02/1.0.0/default/default028mm/{z}/{y}/{x}.jpg",
    grid="equirectangular",
    max_zoom=8,
    attribution='<a href="https://trek.nasa.gov/moon/">NASA Moon Trek</a>: LRO WAC mosaic, NASA/GSFC/Arizona State University',
)
m.add_circles(sites, color="#ffcc33", radius=4, stroke_color="#1d2433", stroke_width=1.5)
m.add(
    "symbols",
    sites,
    text=prop("name"),
    size=12,
    color="#fff",
    halo_color="#1d2433",
    halo_width=1.5,
    anchor=prop("anchor"),
    offset=prop("offset"),
)
# Tycho, pitched over its relief (the TypeScript version's `#tycho`):
# m.fly_to(center=(-11.4, -42.6), zoom=7.4, pitch=62, bearing=180, duration=6000)
m
