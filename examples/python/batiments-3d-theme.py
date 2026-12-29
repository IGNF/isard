"""Bâtiments 3D by an attribute: the IGN's buildings in 3D (3D Tiles) colored by their BD TOPO attributes, a thematic
map (`feature_color`: each building's color from its properties): by use; by height with `set_style`. The buildings'
heights are altitudes, hence the relief."""

from isard_map import Map, js

m = Map(center=(2.3322, 48.8705), zoom=16.6, pitch=55, bearing=-20, basemap="ign-plan-grey", terrain={"model": "ign"})

# A building's color by its use (`usage_1`), a grey for the others
BY_USE = js(
    """(p) => ({ 'Résidentiel': '#f4c95d', 'Commercial et services': '#e4572e', 'Industriel': '#4c6085', 'Religieux': '#39a0ed', 'Sportif': '#13c4a3', 'Annexe': '#8fbc8f' })[p.usage_1] ?? '#bdbdbd'"""
)
# By height (`hauteur`): < 6 m, 6–12 m, 12–20 m, 20–35 m, ≥ 35 m
BY_HEIGHT = js(
    """(p) => typeof p.hauteur !== 'number' ? '#bdbdbd' : p.hauteur < 6 ? '#fde725' : p.hauteur < 12 ? '#7ad151'
      : p.hauteur < 20 ? '#22a884' : p.hauteur < 35 ? '#2a788e' : '#414487'"""
)
# Bâtiments 3D ready-made: its URL, its heights as altitudes, its credit
buildings = m.js.add_tiles3d(m.module("isard").batiments3d(feature_color=BY_USE))
# By height: buildings.set_style(feature_color=BY_HEIGHT)
m
