"""OGC API - Features: the municipalities of the Hochsauerlandkreis from an OGC API - Features service (North
Rhine-Westphalia's cadastre, Geobasis NRW), filtered by the server (a CQL2 filter: `art = 'Gemeinde' AND ueboname =
'Hochsauerlandkreis'`), read as a GeoDataFrame (`ogc_features`, its pages followed by their `next` links), drawn as
fills and outlines."""

from isard_map import Map, ogc_features

COLOR = "#2f6f8f"
DISTRICT = "Hochsauerlandkreis"  # or "Lippe", "Steinfurt", "Rhein-Sieg-Kreis", "Kleve", "Städteregion Aachen"

municipalities = ogc_features(
    "https://ogc-api.nrw.de/lika/v1", "verwaltungseinheit", filter=f"art = 'Gemeinde' AND ueboname = '{DISTRICT}'"
)

m = Map(center=(7.6, 51.35), zoom=7, basemap="osm-positron", projection="mercator")
m.add_fills(municipalities, color=COLOR, opacity=0.45)
m.add_lines(municipalities, color=COLOR, width=1)
m
