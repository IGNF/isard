"""Viewshed: what can be seen from points. From the forecourt of the Sacré-Cœur on the hill of Montmartre, over the
IGN's relief (RGE ALTI) and the BD TOPO buildings raised to their height: the scene is drawn from each observer into a
depth cube, and each pixel on screen tinted by whether something stands between it and every observer that reaches
it. A click on the map adds an observer; its pin drags. On a building, the observer stands on its roof (found in
Python, in the buildings' frame)."""

from isard_map import Map, geoplateforme_wfs, prop
from shapely.geometry import Point

buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.332, 48.877, 2.356, 48.893))
# Their height where the BD TOPO gives it, else 6 m: the roofs observers stand on
buildings["roof"] = buildings.hauteur.fillna(6)

m = Map(
    center=(2.3435, 48.8848),
    zoom=15.6,
    pitch=55,
    bearing=160,
    basemap="ign-plan-grey-vector",
    terrain={"model": "ign"},
    projection="mercator",
)
m.add_extrusions(buildings, height=prop("hauteur", 6), color="#e4e1d8")

# A new observer's settings: 1 m above what it stands on, looking one way as a camera
DEFAULTS = {"height": 1, "range": 900, "direction": 170, "tilt": 0, "fov": 60, "vertical_fov": 120, "opacity": 0.7}
observers = []


def roof_at(lon_lat):
    """Metres of the roof under a point, 0 off the buildings"""
    under = buildings[buildings.contains(Point(lon_lat))]
    return float(under.roof.iloc[0]) if len(under) else 0.0


def show():
    """The observers to the map, each pin raised to the eye on what it stands on"""
    for o in observers:
        o["pin"].set_height(o["base"] + o["height"], o["base"])
    m.set_viewshed(
        [
            {key: value for key, value in o.items() if key not in ("pin", "base")} | {"height": o["base"] + o["height"]}
            for o in observers
        ]
    )


def moved(observer, lon_lat):
    """A pin dropped elsewhere: on the roof there, if any"""
    observer["position"] = lon_lat
    observer["base"] = roof_at(lon_lat)
    show()


def add(lon_lat, **settings):
    """An observer at a place, its pin dragged over the map"""
    pin = m.new("Marker", draggable=True).set_lon_lat(lon_lat).add_to(m)
    observer = {"pin": pin, "position": lon_lat, "base": roof_at(lon_lat), **DEFAULTS, **settings}
    observers.append(observer)
    pin.on("dragend", lambda event: moved(observer, event["lonLat"]))
    show()


m.on("click", lambda click: click.get("lonLat") and add(click["lonLat"]))
add([2.34305, 48.88615])
m
