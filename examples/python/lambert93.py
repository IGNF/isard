"""Data in Lambert-93 on a Web Mercator map: the Géoplateforme's PLAN IGN as served in its Lambert-93 tile matrix set
(2154_10cm_6_20), reprojected by the map's workers, over OpenFreeMap's basemap; the arrondissements of Paris from its
WFS; a GPX file: a boat trip down the Seine and its bridges."""

import pathlib
import xml.etree.ElementTree as ET

from isard_map import Map, geoplateforme_wfs, prop, ref

m = Map(
    center=(2.317, 48.8595),
    zoom=13.2,
    projection="mercator",
    attribution_control={"custom_attribution": ref("isard/geoplateforme:IGN_ATTRIBUTION")},
)

# PLAN IGN in its Lambert-93 grid, reprojected, under the layers added after it; in its Web Mercator grid, as the
# engine draws it: geoplateforme_wmts("GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2", matrix_set="PM", format="image/png", …)
plan = m.module("isard/geoplateforme").geoplateforme_wmts(
    "GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93", matrix_set="2154_10cm_6_20", format="image/jpeg", opacity=0.6
)
raster = m.add_raster(plan)
# Its opacity: raster.set_style(opacity=0.9)

# Working in Lambert-93: its kilometric grid kept to its area of use, that area's rectangle shaded under it, the
# pointer's coordinates in it (a click copies them), the compass facing its north; Web Mercator's grid to compare
m.add_crs_grid(crs="EPSG:3857", color="#c2410c", opacity=0.8, labels=False)
m.add_crs_grid(crs="EPSG:2154", footprint={"color": "#2563eb"})
m.add_control(m.new("NavigationControl", north="EPSG:2154"), "top-right")
m.add_control(m.new("CoordinatesControl", crs="EPSG:2154"), "bottom-left")

# The arrondissements (a frame in any CRS: the map takes it in longitudes and latitudes)
# The arrondissements in Lambert-93 (EPSG:2154), as the Géoplateforme gives them: the map takes them in longitudes and
# latitudes
arrondissements = geoplateforme_wfs(
    "ADMINEXPRESS-COG.LATEST:arrondissement_municipal", (2.25, 48.83, 2.4, 48.89), srs_name="EPSG:2154"
)
m.js.add_lines(data=arrondissements, color="#7a2e8e", width=2.5, dash=[2, 1.5])

# A GPX file: the track as a line, the waypoints (the bridges) as discs and labels
GPX = {"gpx": "http://www.topografix.com/GPX/1/1"}
gpx = ET.parse(pathlib.Path(__file__).parent.parent / "lambert93" / "seine.gpx").getroot()
track = {
    "type": "Feature",
    "properties": {},
    "geometry": {
        "type": "LineString",
        "coordinates": [[float(p.get("lon")), float(p.get("lat"))] for p in gpx.iterfind(".//gpx:trkpt", GPX)],
    },
}
bridges = {
    "type": "FeatureCollection",
    "features": [
        {
            "type": "Feature",
            # Above and below the river in turn, over the basemap's labels of the river
            "properties": {
                "name": w.findtext("gpx:name", "", GPX),
                "anchor": "top" if i % 2 else "bottom",
                "offset": [0, 0.7 if i % 2 else -0.7],
            },
            "geometry": {"type": "Point", "coordinates": [float(w.get("lon")), float(w.get("lat"))]},
        }
        for i, w in enumerate(gpx.iterfind("gpx:wpt", GPX))
    ],
}
m.js.add_lines(data=track, color="#fff", width=7, opacity=0.9)
m.js.add_lines(data=track, color="#1764c4", width=3.5)
m.js.add_circles(data=bridges, color="#fff", radius=5, stroke_color="#1764c4", stroke_width=2.5)
m.js.add_symbols(
    data=bridges,
    text=prop("name"),
    size=12,
    color="#0f3d7a",
    halo_color="#fff",
    halo_width=1.5,
    anchor=prop("anchor"),
    offset=prop("offset"),
    overlap=True,
)

m
