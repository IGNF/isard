"""Swipe on a textured mesh: the photomeshes of the Eurométropole de Strasbourg (open data, 3D Tiles) of 2018 and of
2022 around the cathedral, alone (no relief nor imagery), either side of a line in the middle of the map. The 2018 mesh
is shown left of the line only, the 2022 one right of it only (`set_swipe`'s `other`): two meshes of the same place,
never drawn over each other. The map turns and tilts under the line."""

from isard_map import Map, js

PHOTOMESHES = "https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT"

m = Map(
    center=(7.7505, 48.5817),
    zoom=17,
    pitch=60,
    bearing=70,
    # The meshes alone: no relief nor imagery under them (at their ground's height, they would show through)
    basemap="none",
    # 3D Tiles at once: the engine that draws them from the start, not after the one without them
    tiles3d=True,
)

# The layers as objects of the page, to swipe them: the map's own `addTiles3d` (Map.add_tiles3d makes a layer of data)
page = m.js
# The 2018 mesh is ContextCapture's: its geometric errors call for a lower threshold, for the same detail on screen
before = page.add_tiles3d(url=f"{PHOTOMESHES}/EMS_PM2018_Upgraded/tileset.json", max_screen_space_error=4)
after = page.add_tiles3d(url=f"{PHOTOMESHES}/EMS_PM2022/tileset.json", max_screen_space_error=16)

# The line in the middle, kept there as the map changes size (another place: position=300, CSS pixels from the left)
m.set_swipe(position=js("map.getContainer().clientWidth / 2"), layers=[before], other=[after])
m.on("resize", lambda size: m.set_swipe(position=size["width"] / 2, layers=[before], other=[after]))
m
