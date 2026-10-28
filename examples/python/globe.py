"""The globe: the IGN orthophotos (Géoplateforme; worldwide imagery at low zoom) on a sphere among the stars, turning
slowly until the map is touched; a click flies to the point (van Wijk and Nuij's path, as MapLibre's flyTo), the sphere
blending into Web Mercator on the way. The Moon and Mars have their own examples (moon.py, mars.py)."""

from isard_map import Map, js

m = Map(center=(2.5, 30), zoom=1.4, projection="globe", basemap="ign-ortho")

# Turns a few degrees a second, a step of the map's frames: a gesture stops it (it stops the map's animation)
m.animate(
    js(
        """(() => {
          let last;
          return (now) => {
            const { center } = map.getCamera();
            map.setCamera({ center: [center[0] + ((now - (last ?? now)) / 1000) * 4, center[1]] });
            last = now;
            return true;
          };
        })()"""
    )
)


def fly(click):
    """A click: a flight there, down to the city"""
    if click["lonLat"]:
        m.fly_to(center=click["lonLat"], zoom=12, pitch=45, duration=5000)


m.on("click", fly)
m
