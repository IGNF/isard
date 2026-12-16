"""A drone's video: a video thrown onto the ground from the camera each frame was taken from, as its KLV metadata says
(MISB ST 0601: the platform's place and attitude, the sensor's angles and fields of view, the frame's center),
`add_video` with `klv`, the camera following the video's time. Esri's sample video for Full Motion Video: a drone
following a truck on the Interstate 25 south of Cheyenne (Wyoming), over the NAIP's aerial photography and the Terrain
Tiles' relief. The map opens where the video starts, from the drone's side, as the TypeScript version does; the video
plays in the widget, out of Python's reach, so the map does not follow the frame."""

from isard_map import Map

# Esri's sample (ArcGIS Online), served from isard-data by jsDelivr: the video (1280 x 720, 148 s) and its KLV packets
DATA = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v5/drone"

# Where the video starts, from the drone's side (the TypeScript version's camera at 0 s)
m = Map(center=(-104.851006, 41.106802), zoom=18, pitch=50, bearing=52.61, terrain={}, projection="mercator")
# The USDA's aerial photography (NAIP, public domain) from the USGS National Map, an image service's box for each tile
m.add_raster(
    url="https://imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPImagery/ImageServer/exportImage"
    "?f=image&format=jpg&size=256,256&bboxSR=3857&imageSR=3857&bbox={bbox}",
    attribution="NAIP imagery: USDA, USGS The National Map",
    max_zoom=19,
)
m.add_video(video=f"{DATA}/truck.mp4", klv=f"{DATA}/truck.klv")
m
