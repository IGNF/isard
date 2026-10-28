"""Panoramas: the oriented images of a vehicle's cameras (an immersive sample of Paris, rue Servandoni) projected onto
the scene around the panorama shown, the BD TOPO buildings raised to take them. The map starts walking in, the eye at
the cameras: the drag turns it, the wheel goes to the nearest panorama ahead (or behind), a click on the street to the
one nearest to the point clicked, Z and S to the next and the previous ones."""

from isard_map import Map, geoplateforme_wfs, prop

SAMPLE = "https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/immersive/exampleParis1"

m = Map(center=(2.3346, 48.8505), zoom=18.6, pitch=60, bearing=176, preset="ign-3d")
# The BD TOPO's buildings, raised to their height (10 m where it has none): the images projected onto their walls
buildings = geoplateforme_wfs("BDTOPO_V3:batiment", (2.331, 48.847, 2.338, 48.853))
m.add_extrusions(buildings, height=prop("hauteur", 10), color="#e4e1d8")

panoramas = m.add_panoramas(
    url="https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-{cameraId}-00001_0000{panoId}.jpg",
    orientations_url=f"{SAMPLE}/panoramicsMetaDataParis.geojson",
    calibration_url=f"{SAMPLE}/cameraCalibration.json",
    background_distance=1200,
)
# Straight in the street, at the first panorama
panoramas.enter(index=0)
# Above the street again, the first panorama still projected onto it:
# panoramas.exit(); panoramas.show(0)
m
