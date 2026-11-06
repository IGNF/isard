"""A photo thrown onto the scene: Robot8A's photo of the Hôtel de Ville of Paris (Panoramax, 2024, CC BY-SA 4.0) thrown
onto the BD TOPO's buildings from where it was taken (`add_projected_image` and its camera), on the front it shows and
hidden where the camera does not see."""

from isard_map import Map, geoplateforme_wfs, js

PHOTO = "https://panoramax.openstreetmap.fr/derivates/e9/b0/1e/e3/0b13-4cfc-b518-584c97012e8b/sd.jpg"
buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.3485, 48.855, 2.3545, 48.8582))

m = Map(center=(2.3517, 48.8567), zoom=18.9, pitch=62, bearing=105, basemap="ign-ortho", projection="mercator")
m.add_extrusions(
    buildings,
    # Up to their ridge under a roof of its height where the BD TOPO gives it, else to their eaves (isard's bdtopoRoofs)
    height=js("isard.bdtopoRoofs().height"),
    roof=js("isard.bdtopoRoofs().roof"),
    roof_height=js("isard.bdtopoRoofs().roofHeight"),
    color="#e8e2d4",
)
# The camera: where the photo was taken and its heading, at eye height; its tilt and angle of view fitted to the front
m.add_projected_image(
    image=PHOTO,
    camera={"position": [2.351269, 48.856956], "height": 1.6, "direction": 119, "tilt": 26.5, "fov": 43, "range": 300},
)
m
