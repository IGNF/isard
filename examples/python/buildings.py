"""The BD TOPO's buildings of Saint-Mandé and Vincennes from the Géoplateforme, raised to their height and colored by
it through a ramp."""

from isard_map import Map, geoplateforme_wfs, js

buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.414, 48.84, 2.432, 48.851))

m = Map(
    center=(2.4225, 48.8452),
    zoom=16.4,
    pitch=60,
    bearing=-25,
    basemap="ign-plan-grey-vector",
    projection="mercator",
)
m.add_extrusions(
    buildings,
    # Up to their ridge under a roof of its height where the BD TOPO gives it, else to their eaves (isard's bdtopoRoofs)
    height=js("isard.bdtopoRoofs().height"),
    roof=js("isard.bdtopoRoofs().roof"),
    roof_height=js("isard.bdtopoRoofs().roofHeight"),
    color="#d9d6cc",
    ramp=[[0, "#fde0c5"], [12, "#f59e72"], [25, "#d0587e"], [45, "#6c2167"]],
    values=buildings.hauteur,
)
m
