"""Wind over France: the wind 10 m above the ground from Météo-France's AROME, its run of 24 October 2026 at 15:00 UTC
every 3 hours to 21:00, every 0.025° (about 2.5 km), cut to France from the model's GRIB2 file and packed with CCSDS
as Météo-France packs it, read in a worker (`read_grids`), as particles carried by it (`add_flow`), their trails
colored by its speed. Between two of the model's hours, the field goes from one to the other (`set_time`). The model
covers a box around France; out of it (the bitmap's missing points), no particle is born."""

import datetime
import pathlib

from isard_map import Map

GRIB = pathlib.Path(__file__).parent.parent / "wind-france" / "arome-wind-10m.grib2"
# The model's run: 24 October 2026
DAY = datetime.datetime(2026, 10, 24, tzinfo=datetime.timezone.utc)

m = Map(center=(2.4, 46.4), zoom=5.4, basemap="osm-dark")
# Its 10 m wind's east and north components at 15:00, 18:00 and 21:00, paired by time
fields = m.module("isard").wind_fields(m.read_grids(GRIB.read_bytes()))
wind = m.add_flow(
    fields=fields,
    time=DAY + datetime.timedelta(hours=18),
    playing=True,
    # A finer model, a denser and slower field on screen than the world's
    density=80,
    speed=45,
)

# Another hour: wind.set_time(DAY + datetime.timedelta(hours=20)); wind.pause(), wind.play()
m
