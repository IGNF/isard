"""Wind: the wind 10 m above the ground over the whole world through a day, from the model's own file (NOAA's GFS, its
run of 22 October 2026 at 00:00 UTC, every 6 hours to the next midnight, every degree, in GRIB2) read in a worker
(`read_grids`), its components paired by time (`windFields`), as particles carried by it (`add_flow` with its
`fields`), their trails colored by its speed, on the globe. Between two of the model's hours, the field goes from one
to the other (`set_time`). The particles are born in the view and move at the same speed on screen at any zoom."""

import datetime
import pathlib

from isard_map import Map

GRIB = pathlib.Path(__file__).parent.parent / "wind" / "gfs-wind-10m.grib2"
# The model's run: 22 October 2026 at 00:00 UTC
RUN = datetime.datetime(2026, 10, 22, tzinfo=datetime.timezone.utc)

m = Map(center=(-30, 45), zoom=2.4, basemap="osm-dark")
# Its 10 m wind's east and north components at 0, 6, 12, 18 and 24 hours, paired by time
fields = m.module("isard").wind_fields(m.read_grids(GRIB.read_bytes()))
wind = m.add_flow(fields=fields, time=RUN + datetime.timedelta(hours=6), playing=True)

# Another hour: wind.set_time(RUN + datetime.timedelta(hours=15)); wind.pause(), wind.play()
m
