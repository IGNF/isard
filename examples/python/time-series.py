"""A time for the map: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to
Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (`time`: `{time}` in its URL the
period's layer, formatted in the page), the time control steps the clock through the periods, each shown in turn (`TimeControl`'s `steps`, `play`)."""

from datetime import UTC, datetime

from isard_map import Map, js, ref

# The year each period starts, its layer, its style and its format
PERIODS = [
    (1950, "ORTHOIMAGERY.ORTHOPHOTOS.1950-1965", "normal", "image/png"),
    (2000, "ORTHOIMAGERY.ORTHOPHOTOS2000-2005", "normal", "image/jpeg"),
    (2006, "ORTHOIMAGERY.ORTHOPHOTOS2006-2010", "normal", "image/jpeg"),
    (2011, "ORTHOIMAGERY.ORTHOPHOTOS2011-2015", "normal", "image/jpeg"),
    (2016, "ORTHOIMAGERY.ORTHOPHOTOS2016-2020", "normal", "image/jpeg"),
    (2021, "ORTHOIMAGERY.ORTHOPHOTOS2021-2023", "normal", "image/jpeg"),
    (2024, "ORTHOIMAGERY.ORTHOPHOTOS", "normal", "image/jpeg"),
]
# `{time}` as the Géoplateforme takes it, worked out in the page
FORMAT = js(
    "(time) => { const periods = "
    + str([list(p) for p in PERIODS]).replace("'", '"')
    + "; const [, layer, style, format] = periods.filter(([y]) => y <= time.getUTCFullYear()).pop() ?? periods[0];"
    + " return layer + '&STYLE=' + style + '&FORMAT=' + format; }"
)
# The start of each period, the clock's steps
STEPS = [datetime(year, 1, 1, tzinfo=UTC) for year, *_ in PERIODS]

m = Map(center=(2.787, 48.868), zoom=14, projection="mercator", time=STEPS[0])
m.add_raster(
    url="https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&TILEMATRIXSET=PM"
    "&LAYER={time}&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}",
    max_zoom=18,
    attribution=ref("isard/geoplateforme:IGN_ATTRIBUTION"),
    time={"times": STEPS, "format": FORMAT},
)
# Each period shown two seconds in turn (none of the place's photos between 1965 and 2000)
m.add_control(m.new("TimeControl", steps=STEPS, hold=2000), "bottom-left")
m.play()
m
