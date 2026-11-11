"""Airspace volumes over Grenoble (#265): areas between a floor and a ceiling (`add_volumes`, their floors, ceilings and
colors read from each feature's properties), each above the relief or the sea, translucent, hidden by the mountains
before them: a control zone from the ground, a terminal area over it up to FL 115, a restricted area round a summit (a
point and its `radius`), a low-flying corridor up the Grésivaudan 150 to 600 m above the ground (a line and its
`width`). A radar's range rings (isard's `rangeRings`, called in the page); a flight in space. The areas are made up,
not the published airspace."""

from isard_map import Map, prop

FL115 = 115 * 30.48  # as isard's flightLevel(115): metres above the sea


def area(name, floor, floor_reference, ceiling, ceiling_reference, color, geometry):
    """A volume: its name, its floor and ceiling (metres) and what each is above, its color"""
    return {
        "type": "Feature",
        "properties": {
            "name": name,
            "floor": floor,
            "floorReference": floor_reference,
            "ceiling": ceiling,
            "ceilingReference": ceiling_reference,
            "color": color,
        },
        "geometry": geometry,
    }


AIRSPACE = {
    "type": "FeatureCollection",
    "features": [
        area(
            "CTR",
            0,
            "ground",
            1500,
            "sea",
            "#1c7ed6",
            {
                "type": "Polygon",
                "coordinates": [
                    [
                        [5.18, 45.28],
                        [5.33, 45.44],
                        [5.52, 45.42],
                        [5.6, 45.27],
                        [5.44, 45.16],
                        [5.25, 45.18],
                        [5.18, 45.28],
                    ]
                ],
            },
        ),
        area(
            "TMA",
            1500,
            "sea",
            FL115,
            "sea",
            "#74c0fc",
            {
                "type": "Polygon",
                "coordinates": [
                    [
                        [5.08, 45.2],
                        [5.22, 45.55],
                        [5.68, 45.52],
                        [5.74, 45.22],
                        [5.42, 45.05],
                        [5.08, 45.2],
                    ]
                ],
            },
        ),
        area("R 12", 0, "ground", 3300, "sea", "#e03131", {"type": "Point", "coordinates": [5.904, 45.1261]}),
        area(
            "Corridor",
            150,
            "ground",
            600,
            "ground",
            "#f08c00",
            {
                "type": "LineString",
                "coordinates": [
                    [5.73, 45.2],
                    [5.86, 45.26],
                    [5.98, 45.36],
                    [6.15, 45.47],
                ],
            },
        ),
    ],
}
FLIGHT = {
    "type": "FeatureCollection",
    "features": [
        {
            "type": "Feature",
            "properties": {},
            "geometry": {
                "type": "LineString",
                "coordinates": [
                    [4.95, 45.3, 3600],
                    [5.25, 45.3, 3000],
                    [5.5, 45.26, 2400],
                    [5.72, 45.2, 1800],
                    [5.85, 45.15, 2600],
                    [6.05, 45.1, 3200],
                ],
            },
        }
    ],
}
LABEL = {"size": 13, "color": "#1f2933", "halo_color": "#fff", "halo_width": 2, "overlap": True}

m = Map(
    center=(5.58, 45.24),
    zoom=9.1,
    pitch=62,
    bearing=-55,
    basemap="ign-ortho",
    terrain={"model": "ign"},
    projection="mercator",
)
volumes = m.add_volumes(
    data=AIRSPACE,
    color=prop("color"),
    floor=prop("floor"),
    floor_reference=prop("floorReference"),
    ceiling=prop("ceiling"),
    ceiling_reference=prop("ceilingReference"),
    radius=6000,
    width=3000,
    opacity=0.35,
)
m.js.add_symbols(data=AIRSPACE, text=prop("name"), **LABEL)

# The radar's range rings every 10 km to 30, on the Croix de Chamrousse, and their labels at their north
ranges = m.module("isard").range_rings([5.904, 45.1261], [10_000, 20_000, 30_000])
m.js.add_lines(data=ranges.get("rings"), color="#fff", width=1.5, dash=[3, 2])
m.js.add_symbols(data=ranges.get("labels"), text=prop("label"), **{**LABEL, "size": 11})
# The flight in space, above the sea
m.js.add_lines(data=FLIGHT, color="#fff", width=3, altitude_reference="sea")
# The stretches it spends in each volume: volumes.along([[lon, lat, altitude], …]), in the page
m
