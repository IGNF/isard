"""3D Tiles: the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, open data) over the IGN orthophoto."""

from isard_map import Map

m = Map(
    center=(3.0635, 50.6366), zoom=17, pitch=55, bearing=30, basemap="ign-ortho", projection="mercator", tiles3d=True
)
m.add_tiles3d(
    "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json", max_screen_space_error=8
)
m
