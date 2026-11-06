"""A video in the scene: MDN's sample video (CC0) thrown onto the Hôtel de Ville of Paris from the middle of its square,
as a projector would at a show (`add_video` and its camera): on the building's front and the square the projector
sees, the BD TOPO's buildings raised so that they catch it and hide what lies behind them."""

from isard_map import Map, geoplateforme_wfs, js

VIDEO = "https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4"
buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.3485, 48.855, 2.3545, 48.8582))

m = Map(center=(2.3517, 48.8567), zoom=18.6, pitch=62, bearing=85, basemap="ign-ortho", projection="mercator")
m.add_extrusions(
    buildings,
    # Up to their ridge under a roof of its height where the BD TOPO gives it, else to their eaves (isard's bdtopoRoofs)
    height=js("isard.bdtopoRoofs().height"),
    roof=js("isard.bdtopoRoofs().roof"),
    roof_height=js("isard.bdtopoRoofs().roofHeight"),
    color="#e8e2d4",
)
# The projector: in the middle of the square, 8 m up, looking east at the building's front
m.add_video(
    video=VIDEO,
    camera={"position": [2.3512, 48.85675], "height": 8, "direction": 100, "tilt": 5, "fov": 45, "range": 250},
)
m
