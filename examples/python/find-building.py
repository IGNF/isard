"""Find a building: an address looked up in the Géoplateforme's completion (`geoplateformeGeocode`, run in the page),
the building there found in the BD TOPO (its WFS around the address's point: its footprint, its ground's altitude, its
height), framed from its ground to its roof (`fit_bounds` with a box in space), the tiles of Bâtiments 3D over it
loaded to their finest level (`refine`), the building found in them by its BD TOPO id (`find`) and colored
(`feature_color`). The calls run in order in the page, each awaited."""

import math

from isard_map import Map, geoplateforme_wfs, js
from shapely.geometry import Point

m = Map(
    center=(2.3317, 48.8708),
    zoom=15.6,
    pitch=50,
    bearing=-20,
    basemap="ign-plan",
    # The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
    terrain={"model": "ign"},
)
isard = m.module("isard")
layer = m.js.add_tiles3d(isard.batiments3d(color="#d0d0d0"))


def frame(lon, lat):
    """Frames the building at a point, loads its tiles to their finest level, then finds and colors it. An address's
    point stands on the facade: the nearest building within some 15 metres. Its box in heights above the ellipsoid: its
    BD TOPO altitudes (NGF-IGN69) raised by the geoid's height there (the page's `map.geoidHeight`); its roof's where
    the BD TOPO has one (not Paris yet), else its ground's and its height"""
    d = 15 / 111_320
    dlon = d / math.cos(math.radians(lat))
    around = geoplateforme_wfs("BDTOPO_V3:batiment", (lon - dlon, lat - d, lon + dlon, lat + d))
    around = around[around.hauteur.notna() & around.altitude_minimale_sol.notna()]
    if around.empty:
        print("No building of the BD TOPO there.")
        return
    building = around.loc[around.geometry.distance(Point(lon, lat)).idxmin()]
    west, south, east, north = building.geometry.bounds
    ground = building.altitude_minimale_sol
    roof = building.altitude_maximale_toit
    top = ground + building.hauteur if roof is None or math.isnan(roof) else roof
    geoid = f"map.geoidHeight([{lon}, {lat}])"
    box = {"bounds": [west, south, east, north], "bottom": js(f"{ground} + {geoid}"), "top": js(f"{top} + {geoid}")}
    is_it = f"(properties) => properties.cleabs === {building.cleabs!r}"

    m.fit_bounds(box, pitch=55, padding=80, fly=True)
    layer.refine(box)
    layer.set_style(feature_color=js(f"(properties) => (({is_it})(properties) ? '#ff5a1f' : undefined)"))
    layer.find(js(is_it), then=lambda found: print("Found in Bâtiments 3D." if found else "Not in Bâtiments 3D."))


def show(address):
    """The building at an address: its place from the completion, asked of the page, then `frame`"""
    places = isard.geoplateforme_geocode(address, count=1)
    places.value(then=lambda found: frame(*found[0]["lonLat"]) if found else print("No such address."))


show("12 rue de la Paix, Paris")
m
