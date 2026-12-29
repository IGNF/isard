"""The communes of Paris and its suburbs from the Géoplateforme (ADMIN EXPRESS), colored by population through a
ramp of values, outlined, named."""

from isard_map import Map, geoplateforme_wfs, prop, ref

communes = geoplateforme_wfs("ADMINEXPRESS-COG.LATEST:commune", (2.15, 48.72, 2.62, 48.95))

m = Map(
    center=(2.39, 48.84),
    zoom=10.6,
    projection="mercator",
    attribution_control={"custom_attribution": ref("IGN_ATTRIBUTION")},
)
# One value per feature, colored by the ramp
m.add_fills(
    communes,
    color="#999",
    opacity=0.55,
    ramp=[[0, "#f7fbff"], [20_000, "#9ecae1"], [60_000, "#3182bd"], [150_000, "#08306b"]],
    values=communes.population,
)
m.add_lines(communes, color="#fff", width=[[9, 0.5], [14, 2]])
m.add(
    "symbols",
    communes,
    text=prop("nom_officiel"),
    size=[[10, 10], [14, 14]],
    color="#1d2433",
    halo_color="#fff",
    halo_width=1.5,
    min_zoom=10.5,
)
m.on_click(lambda click: click["feature"] and print(click["feature"]["properties"]["nom_officiel"]))
m
