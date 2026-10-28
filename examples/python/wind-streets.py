"""Wind in the streets: the wind through the streets of Paris around the Louvre, as particles at street level between
the buildings of OpenFreeMap's Liberty style (`vector_tiles().street_wind`): the air goes round the blocks and faster
through the narrow streets (a potential flow round the buildings' footprints, computed in a worker). The wind far away
is NOAA's GFS model's at the map's center (`windAt` over its GRIB2 file, read by `read_grids`) at noon UTC on
22 October 2026; another hour turns the streets' flow at once (`set_wind`)."""

import datetime
import math
import pathlib

from isard_map import Map, ref

GRIB = pathlib.Path(__file__).parent.parent / "wind" / "gfs-wind-10m.grib2"
# The model's run: 22 October 2026 at 00:00 UTC, its 10 m wind every 6 hours
RUN = datetime.datetime(2026, 10, 22, tzinfo=datetime.timezone.utc)
CENTER = (2.3376, 48.8606)
POINTS = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"]

m = Map(center=CENTER, zoom=16.4, pitch=55, bearing=30, basemap="none")
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
tiles.vectors()
tiles.labels()

isard = m.module("isard")
fields = isard.wind_fields(m.read_grids(GRIB.read_bytes()))
streets = tiles.street_wind(
    colors=[[0, "#1d4e89"], [2, "#2a9d8f"], [4, "#e9c46a"], [7, "#e76f51"], [10, "#9b2226"]],
    width=2.5,
    density=90,
    speed=120,
    playing=True,
)


def told(wind):
    """The wind in words: its speed and where it comes from"""
    if wind:
        u, v = wind
        bearing = (math.degrees(math.atan2(-u, -v)) + 360) % 360
        print(f"{math.hypot(u, v):.1f} m/s from the {POINTS[round(bearing / 45) % 8]}")


def set_hour(hour):
    """The model's wind at the map's center at `hour` (UTC) for the streets"""
    wind = isard.wind_at(fields, RUN + datetime.timedelta(hours=hour), list(CENTER), then=told)
    streets.set_wind(wind)


set_hour(12)
m
