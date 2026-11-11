"""Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
Courmayeur past the massif are seen (`add_line_of_sight`: the scene's depth drawn from the terrace looking at each
point), each line green up to the first surface in the way and red past it, on the IGN relief over the worldwide
Terrain Tiles and its orthophotos over Sentinel-2, each point named; what
each measured printed (`measure`)."""

from isard_map import Map, prop

FROM = [6.88745, 45.87855, 2]  # the Aiguille du Midi's terrace, 2 m up
TARGETS = {
    "Chamonix, its church": [6.8694, 45.9237, 0],
    "Le Brévent": [6.8378, 45.9339, 0],
    "The Mont Blanc": [6.8652, 45.8326, 0],
    "Courmayeur": [6.9725, 45.7965, 0],
}

# The IGN's relief over the worldwide Terrain Tiles, its orthophotos over Sentinel-2: Italy beyond the massif too
m = Map(
    center=(6.885, 45.885),
    zoom=12.2,
    pitch=62,
    bearing=200,
    basemap="none",
    terrain={"sources": [{"model": "terrain-tiles"}, {"model": "ign"}]},
    projection="mercator",
)
m.add_raster(
    url="https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif",
    attribution="Copernicus Sentinel-2 data 2025 (ESA)",
)
m.add_raster(m.module("isard").geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg"))

# The terrace and the points it looks at, named over them
m.js.add_symbols(
    data={
        "type": "FeatureCollection",
        "features": [
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": at[:2]}, "properties": {"name": name}}
            for name, at in {"Aiguille du Midi": FROM, **TARGETS}.items()
        ],
    },
    text=prop("name"),
    size=13,
    color="#1b1b1b",
    halo_color="#fff",
    halo_width=2,
    overlap=True,
    anchor="bottom",
    offset=[0, -0.4],
)


def report(name):
    """What a line measured, printed"""
    return lambda result: print(
        f"{name}: {'seen' if result['visible'] else 'hidden'}, {result['distance'] / 1000:.1f} km"
    )


for name, to in TARGETS.items():
    m.js.add_line_of_sight({"from": FROM, "to": to}).measure(then=report(name))
m
