"""A time for the map: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to
Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (`time`: `{time}` in its URL the
period's layer, formatted in the page), the time control runs the clock over 76 years (`TimeControl`, `play`)."""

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
START, END = datetime(1950, 1, 1, tzinfo=UTC), datetime(2026, 1, 1, tzinfo=UTC)

m = Map(center=(2.787, 48.868), zoom=14, projection="mercator", time=START)
m.add_raster(
    url="https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&TILEMATRIXSET=PM"
    "&LAYER={time}&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}",
    max_zoom=18,
    attribution=ref("isard/geoplateforme:IGN_ATTRIBUTION"),
    time={"times": [datetime(year, 1, 1, tzinfo=UTC) for year, *_ in PERIODS], "format": FORMAT},
)
# Two years a second
m.add_control(m.new("TimeControl", range=[START, END], speed=2 * 365.25 * 86_400), "bottom-left")
m.play()
m
