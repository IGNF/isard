"""A drone's video: an infrared video thrown onto the ground from the camera each frame was taken from, as its KLV
metadata says (MISB ST 0601: the platform's place and attitude, the sensor's angles and fields of view, the frame's
center), `add_video` with `klv`, the camera following the video's time. An extract of the MISB's sample "Night Flight
IR": the approach to a building near Cold Lake (Alberta) and the flight over it, over Sentinel-2's imagery and the
Terrain Tiles' relief."""

from isard_map import Map

DATA = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v3/drone"

m = Map(center=(-110.0565, 54.7899), zoom=16, pitch=55, bearing=322, terrain={}, projection="mercator")
# EOX's Sentinel-2 cloudless of 2016 (CC BY 4.0)
m.add_raster(
    url="https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg",
    attribution="Sentinel-2 cloudless by EOX IT Services GmbH (contains modified Copernicus Sentinel data 2016)",
)
m.add_video(video=f"{DATA}/night-flight-ir.mp4", klv=f"{DATA}/night-flight-ir.klv")
m
