"""Viewshed over a textured mesh: the photomesh of the Eurométropole de Strasbourg (2022, open data) in 3D Tiles, on
the IGN relief (RGE ALTI), around the cathedral. The mesh's surfaces are drawn into each observer's depth cube as the
relief is: its walls and roofs hide what lies behind them, and are tinted seen or hidden. Only the tiles the map
loaded for its view hide anything, at the detail chosen for the camera. A click on the map adds an observer where the
click meets the mesh, on a roof as on the ground (`pick_surface`); its pin drags over the mesh (`surface_at`)."""

from isard_map import Map

m = Map(
    center=(7.7505, 48.5817),
    zoom=17,
    pitch=60,
    bearing=70,
    preset="ign-ortho-3d",
    # 3D Tiles at once: the engine that draws them from the start, not after the one without them
    tiles3d=True,
)
m.add_tiles3d(
    "https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT/EMS_PM2022/tileset.json",
    # Coarser than the Lille example's: a heavy mesh, drawn six times more from each observer
    max_screen_space_error=16,
)

# A new observer's settings: 1 m above what it stands on, looking one way as a camera
DEFAULTS = {"height": 1, "range": 400, "direction": 60, "tilt": 0, "fov": 90, "vertical_fov": 120, "opacity": 0.7}
observers = []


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


def stand(observer, base):
    """What the observer stands on: metres above the relief of the surface under it"""
    observer["base"] = base or 0
    show()


def moved(observer, lon_lat):
    """A pin dropped elsewhere: on the surface there"""
    observer["position"] = lon_lat
    m.surface_at(lon_lat, then=lambda base: stand(observer, base))


def add(lon_lat, standing=0, **settings):
    """An observer at a place, `standing` metres above the relief, its pin dragged over the mesh"""
    pin = m.new("Marker", draggable=True).set_lon_lat(lon_lat).add_to(m)
    observer = {"pin": pin, "position": lon_lat, "base": standing, **DEFAULTS, **settings}
    observers.append(observer)
    pin.on("dragend", lambda event: moved(observer, event["lonLat"]))
    show()


def picked(click, hit):
    """An observer where the click meets the mesh, or the relief"""
    if hit:
        add(hit["lonLat"], hit["height"])
    elif click.get("lonLat"):
        add(click["lonLat"])


m.on("click", lambda click: m.pick_surface(click["point"], then=lambda hit: picked(click, hit)))
# On the cathedral's square, looking along its front
add([7.7499, 48.5816])
m
