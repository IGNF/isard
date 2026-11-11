"""A GeoPackage (#267, the DGIWG profile's files): Briançon carried in one SQLite file, read in place by range requests
in the page. Its tile table (PLAN IGN in the Géoplateforme's Lambert-93 tile matrix set) reprojected from its grid
(`add_geo_package`); its feature table (the forts, in Lambert-93) read as GeoJSON there (isard's `openGeoPackage`, in
the page: `m.module`) and drawn by geometry type (`js`: a filter run in the page)."""

from isard_map import Map, js, prop

GPKG = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v10/gpkg/briancon.gpkg"

m = Map(center=(6.648, 44.9005), zoom=14.2, projection="mercator")
m.js.add_geo_package(url=GPKG, attribution="© IGN")

forts = m.module("isard").open_geo_package(GPKG).features("forts")
polygon = js("(p, i) => p.name === 'Cité Vauban'")
point = js("(p, i) => p.name !== 'Cité Vauban'")
m.js.add_fills(data=forts, color="#c0392b", opacity=0.25, filter=polygon)
m.js.add_lines(data=forts, color="#8a1c1c", width=2.5, filter=polygon)
m.js.add_circles(data=forts, color="#c0392b", radius=6, stroke_color="#fff", stroke_width=2, filter=point)
m.js.add_symbols(
    data=forts,
    text=prop("name"),
    size=13,
    color="#5c1010",
    halo_color="#fff",
    halo_width=2,
    anchor="top",
    offset=[0, 0.8],
)
m
