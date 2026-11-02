"""Find a building: the tallest buildings around the Opéra found by their attributes in the BD TOPO (its WFS: their
footprint, their ground's altitude, their height). `show` frames one from its ground to its roof (`fit_bounds` with a
box in space), loads the tiles of Bâtiments 3D over it to their finest level (`refine`), finds it there by its BD TOPO
id (`find`) and colors it (`feature_color`). The calls run in order in the page, each awaited."""

import math

from isard_map import Map, geoplateforme_wfs, js

buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.325, 48.867, 2.338, 48.875))
tallest = buildings[buildings.hauteur.notna() & buildings.altitude_minimale_sol.notna()].nlargest(12, "hauteur")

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


def show(building):
    """Frames a building, loads its tiles to their finest level, then finds and colors it. Its box in heights above the
    ellipsoid: its BD TOPO altitudes (NGF-IGN69) raised by the geoid's height there (the page's `map.geoidHeight`); its
    roof's where the BD TOPO has one (not Paris yet), else its ground's and its height"""
    west, south, east, north = building.geometry.bounds
    ground = building.altitude_minimale_sol
    roof = building.altitude_maximale_toit
    top = ground + building.hauteur if roof is None or math.isnan(roof) else roof
    geoid = f"map.geoidHeight([{(west + east) / 2}, {(south + north) / 2}])"
    box = {"bounds": [west, south, east, north], "bottom": js(f"{ground} + {geoid}"), "top": js(f"{top} + {geoid}")}
    is_it = f"(properties) => properties.cleabs === {building.cleabs!r}"

    m.fit_bounds(box, pitch=55, padding=80, fly=True)
    layer.refine(box)
    layer.set_style(feature_color=js(f"(properties) => (({is_it})(properties) ? '#ff5a1f' : undefined)"))
    layer.find(js(is_it), then=lambda found: print("Found in Bâtiments 3D." if found else "Not in Bâtiments 3D."))


# The tallest; another one: show(tallest.iloc[3])
show(tallest.iloc[0])
m
