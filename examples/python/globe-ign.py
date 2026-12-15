"""Globe IGN: the IGN's data on the globe. The orthophotos over the relief (RGE ALTI), PLAN IGN's vector tiles drawn
over them as geometry, not images (`vectors()`: its roads, water and lines stay vectors, sharp at any zoom and pitch on
the relief; its land fills, the buildings, the relief's and the parcels' layers left out) and their labels, their
buildings raised to their height wherever the map goes (a `fill-extrusion` layer of the same vector tiles); a scale, a minimap,
the navigation buttons and a search of the Géoplateforme's places."""

from isard_map import Map, js, ref

m = Map(center=(2.351323, 48.856712), zoom=15.5, pitch=45, preset="ign-ortho-3d", projection="globe")

# What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers
OVER_ORTHO = js(
    """(layer) =>
      !['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'].some((name) => layer['source-layer']?.includes(name)) &&
      layer.type !== 'background' &&
      (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false))"""
)

plan = m.vector_tiles(style=ref("PLAN_STYLES.standard"))
# The buildings of the same tiles (bati_surf, which the style draws flat) raised to their height, under the labels;
# their surfaces without a height (cemeteries, sports grounds) left out
plan.vectors(
    layers=OVER_ORTHO,
    extra_layers=[
        {
            "id": "buildings",
            "type": "fill-extrusion",
            "source-layer": "bati_surf",
            "filter": [">", ["coalesce", ["get", "hauteur"], 0], 0],
            "paint": {"fill-extrusion-color": "#e4e1d8", "fill-extrusion-height": ["get", "hauteur"]},
        }
    ],
)
plan.labels(layers=OVER_ORTHO)

m.add_control(m.new("SearchControl"), "top-right")
m.add_control(m.new("NavigationControl", visualize_pitch=True), "top-right")
m.add_control(m.new("ScaleControl"), "bottom-left")
m.add_control(m.new("MinimapControl"), "bottom-right")
m
