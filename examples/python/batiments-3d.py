"""Bâtiments 3D: the IGN's buildings of France in 3D (3D Tiles 1.1: their roofs from the BD TOPO and the LiDAR HD, a
beta) over OpenFreeMap's Liberty style, its ground as images draped over the IGN relief (`raster`: the light way), in
place of its raised buildings where they have some (`vectors(layers=its buildings, buildings3d=…)`: the style's kept
elsewhere); its trees, street lamps, furniture and labels, hidden behind the buildings. The buildings' heights are
altitudes, hence the relief. The streets stay geometry, to glow at night. A building clicked prints its BD TOPO
attributes (`pick_feature`). The camera tilts up to the horizon (`max_pitch=85`)."""

import datetime

from isard_map import Map, js, ref

# A summer noon at the Opéra (a blue sky, a white light), and the night
DAY = datetime.datetime(2026, 6, 21, 10, 30)
NIGHT = datetime.datetime(2026, 6, 21, 21, 30)

m = Map(
    center=(2.3322, 48.8705),
    zoom=16.8,
    pitch=62,
    # Tilted up to the horizon, the sky over the city
    max_pitch=85,
    bearing=-20,
    basemap="none",
    # The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
    terrain={"model": "ign"},
    # Less drawn on a device that cannot keep up: fewer pixels, then no shadows, coarser buildings far away
    quality="auto",
    sun={"date": DAY},
)
# The night, the streets glowing and the windows lit: m.set_sun(date=NIGHT)

tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))

# The ground, the streets, the water as images draped over the relief: the light way under 3D buildings (as geometry on
# the relief, they cost some three times as much a frame)
tiles.raster(layers=js("(l) => l.type !== 'fill-extrusion'"))

# The streets as geometry (they glow at night), the buildings of Bâtiments 3D where it has some, a neutral grey, the
# style's raised elsewhere
city = tiles.vectors(
    layers=js("(l) => l.type === 'fill-extrusion' || isard.isStreet(l)"),
    buildings3d=m.module("isard/geoplateforme").batiments3d(color="#d0d0d0"),
)

tiles.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
tiles.lamps()
tiles.furniture()
# The streets, places and stations named, not the shops (OpenFreeMap Liberty's `poi_r1`, `poi_r7`, `poi_r20`)
tiles.labels(layers=js("(l) => !/^poi_r\\d+$/.test(l.id)"))

# The attributes shown, by their BD TOPO name: what a building is used for, its height, storeys, dwellings, age
SHOWN = {
    "usage_1": "Use",
    "usage_2": "Also",
    "nature": "Kind",
    "hauteur": "Height (m)",
    "nombre_d_etages": "Storeys",
    "nombre_de_logements": "Dwellings",
    "date_d_apparition": "Built",
    "identifiants_rnb": "RNB",
    "cleabs": "BD TOPO",
}


def building(hit):
    """A building of Bâtiments 3D picked: its attributes"""
    properties = (((hit or {}).get("feature") or {}).get("properties")) or {}
    for name, label in SHOWN.items():
        value = properties.get(name)
        if value not in (None, ""):
            print(f"{label}: {str(value)[:4] if name == 'date_d_apparition' else value}")
    if properties:
        print()


buildings = city.get("buildings3d")
m.on("click", lambda click: m.pick_feature(click["point"], {"layers": [buildings]}, then=building))
m
