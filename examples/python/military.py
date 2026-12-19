"""A tactical situation (#266): units drawn as their military symbols from their codes and the plan's tactical graphics
from their codes and control points, through `isard/military` called in the page (`m.module`), milsymbol the page's
(`ref("milsymbol:provider")`), each symbol's designation from its properties (`js`: code run in the page). The codes in
both forms: MIL-STD-2525C's letters and the 20 digits of 2525D and APP-6D. Made up for the example."""

from isard_map import Map, js, prop, ref


def unit(sidc, name, lon, lat):
    """A unit: its code and its designation at a point"""
    return {
        "type": "Feature",
        "properties": {"sidc": sidc, "name": name},
        "geometry": {"type": "Point", "coordinates": [lon, lat]},
    }


UNITS = {
    "type": "FeatureCollection",
    "features": [
        # Friendly: an infantry company (2525D), an armoured battalion (2525C), an artillery battery (2525D), a
        # motorized infantry company (2525C)
        unit("10031000151211000000", "A/1", 4.255, 49.06),
        unit("SFGPUCA----F---", "2", 4.3, 49.045),
        unit("10031000151303000000", "B/3", 4.36, 49.03),
        unit("SFGPUCIM---E---", "C/4", 4.455, 49.065),
        # Hostile: a mechanized infantry company (2525D), an armoured company (2525C)
        unit("10061000151211020000", "", 4.3, 49.2),
        unit("SHGPUCA----E---", "", 4.43, 49.195),
    ],
}
# Each graphic: its code, its control points, its name and width
GRAPHICS = [
    ("10032500181101000000", [[4.36, 49.0], [4.355, 49.12], [4.37, 49.25]], {}),  # a brigade boundary
    ("GFGPGLP----KUSX", [[4.18, 49.14], [4.35, 49.15], [4.52, 49.14]], {"name": "BLUE"}),  # phase line BLUE
    ("10032500001514030000", [[4.26, 49.075], [4.275, 49.13], [4.295, 49.18]], {"name": "GOLD", "width": 2500}),
    ("GFGPOLAGS------", [[4.45, 49.08], [4.44, 49.175]], {"width": 1800}),  # the supporting attack
    ("10032500001517000000", [[4.27, 49.19], [4.33, 49.19], [4.34, 49.215], [4.28, 49.22]], {"name": "EAGLE"}),
    ("GFGAGAA--------", [[4.4, 49.015], [4.47, 49.015], [4.47, 49.045], [4.4, 49.045]], {"name": "OAK"}),  # planned
]

m = Map(center=(4.35, 49.11), zoom=10.2, pitch=35, basemap="ign-plan", projection="mercator")
military = m.module("isard/military")

military.add_tactical_graphics(
    m.js,
    military.merge_tactical([military.tactical_graphic(sidc, points, options) for sidc, points, options in GRAPHICS]),
)
military.add_military_symbols(
    m.js,
    {
        "provider": ref("milsymbol:provider"),
        "data": UNITS,
        "sidc": prop("sidc"),
        "symbol": js("(p) => ({ uniqueDesignation: p.name })"),
        "size": 28,
    },
)
m
