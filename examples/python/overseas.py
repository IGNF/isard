"""Overseas in UTM: Guadeloupe drawn flat in the Antilles' grid (`projection="EPSG:5490"`, UTM 20 N), as iTowns'
`PlanarView` draws it: PLAN IGN over the IGN's relief, the grid's kilometres, the pointer's coordinates in it, the
compass facing its north."""

from isard_map import Map, ref

m = Map(
    center=(-61.66, 16.044),
    zoom=12.6,
    pitch=55,
    bearing=20,
    projection="EPSG:5490",
    basemap="ign-plan",
    terrain={"model": "ign", "exaggeration": 1.5},
    attribution_control={"custom_attribution": ref("isard/geoplateforme:IGN_ATTRIBUTION")},
)

m.add_crs_grid(crs="EPSG:5490")
m.add_control(m.new("NavigationControl", visualize_pitch=True, north="EPSG:5490"), "top-right")
m.add_control(m.new("CoordinatesControl", crs="EPSG:5490"), "bottom-left")
m
