"""A raster within an area: the coastal chart of the SHOM and the IGN at sea, over the orthophotos the land keeps (the
layer's `mask`, the communes of the coast its polygons, the chart outside them), around Saint-Malo; its edge follows the
coast at any zoom."""

from isard_map import Map, geoplateforme_wfs

# The land: the communes of the coast (ADMIN EXPRESS), their outlines following it
land = geoplateforme_wfs("ADMINEXPRESS-COG.LATEST:commune", (-2.2, 48.55, -1.85, 48.72))

m = Map(center=(-2.03, 48.63), zoom=13.2, basemap="ign-ortho", projection="mercator")
chart = m.add_raster(
    m.module("isard").geoplateforme_wmts(
        "GEOGRAPHICALGRIDSYSTEMS.COASTALMAPS",
        matrix_set="PM_6_16",
        min_zoom=6,
        mask={"polygons": land, "outside": True},
    )
)
# The mask turned over, the chart on the land: chart.set_mask({"polygons": land, "outside": False})
m
