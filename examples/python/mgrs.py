"""Positions in MGRS, as defence and civil security teams give them: the MGRS grid over the map (`add_mgrs_grid`), its
100 km squares named far out, its 10 km and 1 km lines labelled with their kilometres closer in; the pointer's position
in MGRS (a click copies it); the search box reading one (`31U DQ 48252 11954`) as well as a place's name; a position
given in MGRS marked."""

from isard_map import Map

m = Map(center=(2.75, 48.78), zoom=8.6, projection="mercator", basemap="ign-plan")

m.add_mgrs_grid()
m.add_control(m.new("SearchControl"), "top-right")
m.add_control(m.new("CoordinatesControl", crs="MGRS"), "bottom-left")

# 31U DQ 48252 11954: the middle of the metre it names (isard's `fromMgrs`), written back to 100 m (`toMgrs`)
place = {
    "type": "FeatureCollection",
    "features": [
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [2.294507, 48.858396]}, "properties": {}}
    ],
}
# A glow around it, fading from its center to its edge (`blur`: 1, MapLibre's `circle-blur`)
m.js.add_circles(data=place, color="rgba(192, 57, 43, 0.45)", radius=22, blur=1)
m.js.add_circles(data=place, color="#c0392b", radius=6, stroke_color="#fff", stroke_width=2)
m.js.add_symbols(
    data=place,
    text="31U DQ 482 119",
    size=13,
    color="#c0392b",
    halo_color="#fff",
    halo_width=2,
    anchor="left",
    offset=[0.8, 0],
)

m
