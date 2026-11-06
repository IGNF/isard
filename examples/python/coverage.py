"""A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`set_viewshed` with `altitude`), on the
IGN relief; `cover` shows another altitude."""

from isard_map import Map

m = Map(
    center=(5.78, 45.17),
    zoom=10.6,
    pitch=58,
    bearing=125,
    basemap="ign-ortho",
    terrain={"model": "ign"},
    projection="mercator",
)


def cover(altitude):
    """The radar's coverage at an altitude (metres): 15 m up on the summit, all round, 40 km"""
    m.set_viewshed(
        {
            "position": [5.9053, 45.1242],
            "height": 15,
            "range": 40_000,
            "altitude": altitude,
            "visible_color": "#2f9e44",
            "hidden_color": "#e03131",
            "opacity": 0.6,
        }
    )


cover(2500)
m
