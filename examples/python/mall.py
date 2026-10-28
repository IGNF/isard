"""Inside a shopping mall: Westfield Les 4 Temps at La Défense, its five floors stacked as they stand, as OpenStreetMap
maps them indoors (`indoor=*`, a `level` each): the shops colored by what they sell, their walls, the corridors, the
escalators and stairs climbing from floor to floor, the lifts, the toilets, the information desks and the entrances,
raised as geometry (extrusions) over the city's vector map, named at their floor (symbols with a `height`). A click
tells what is there. The features' style is that of `examples/mall/indoor.ts`, computed here into their properties."""

import json
import pathlib

from isard_map import Map, js, prop, ref

MALL = pathlib.Path(__file__).parent.parent / "mall" / "les-4-temps.geojson"

# The colors of the shops by what they sell, of the ways between floors and of the facilities
CATEGORIES = {
    "fashion": ("Fashion and beauty", "#e7a1b6"),
    "food": ("Food and drink", "#f0b05a"),
    "services": ("Services and health", "#7cb6d6"),
    "leisure": ("Leisure, home, culture", "#98c475"),
    "shop": ("Other shops", "#b9a8e0"),
    "vacant": ("Vacant", "#d6d2ca"),
    "other": ("Other rooms", "#cfcac0"),
}
WAYS = {
    "escalator": ("Escalators", "#4f6278"),
    "steps": ("Stairs", "#a39a8a"),
    "Lift": ("Lifts", "#5aa0d8"),
    "WC": ("Toilets", "#2f6fd1"),
    "Info": ("Information", "#e58a1f"),
    "Entrance": ("Entrances", "#2e8b57"),
}

# Metres between two floors, a slab's thickness; the lowest floor on the ground, the others over it
STOREY, SLAB, LOWEST = 7, 0.3, -2
# Over the floor a feature stands on: its foot and its top, metres
RISE = {
    "level": (0, SLAB),
    "area": (SLAB, SLAB + 0.15),
    "corridor": (SLAB, SLAB + 0.15),
    "room": (SLAB, SLAB + 0.3),
    "partition": (SLAB, 3.3),
    "wall": (0, 3.6),
    "column": (0, 3.6),
    "facility": (SLAB, 2.2),
}


def at(level):
    """Where a floor stands, metres"""
    return (level - LOWEST) * STOREY


def extent(p):
    """Where a feature stands and how high it rises: a step between its two floors, a lift through its floors, the
    rest over its floor"""
    if p["kind"] in ("escalator", "steps"):
        step, steps, climb = p.get("step", 0), p.get("steps", 1), at(p["top"]) - at(p["level"])
        return at(p["level"]) + step / steps * climb + SLAB, at(p["level"]) + (step + 1) / steps * climb + SLAB + 0.4
    if p["kind"] == "elevator":
        return at(p["level"]), at(p["top"]) + 3.2
    foot, top = RISE.get(p["kind"], (0, 0))
    return at(p["level"]) + foot, at(p["level"]) + top


def color(p):
    """A shop's color by what it sells (its walls a little darker), a way's, a facility's"""
    shop = CATEGORIES[p.get("category") or "other"][1]
    kind = p["kind"]
    if kind == "partition":
        return "#" + "".join(f"{round(int(shop[i : i + 2], 16) * 0.8):02x}" for i in (1, 3, 5))
    if kind in ("escalator", "steps"):
        return WAYS[kind][1]
    if kind == "facility":
        return WAYS.get(p.get("label", ""), ("", "#6d6d6d"))[1]
    others = {"room": shop, "wall": "#8d877e", "column": "#8d877e", "level": "#dcd6cb", "elevator": WAYS["Lift"][1]}
    return others.get(kind, "#ece7de")


def describe(p):
    """What a click on a feature tells: a shop, a facility, a way between floors; None for the rest"""
    kind = p["kind"]
    if kind in ("room", "partition"):
        lowest, highest = p.get("floors") or (p["level"], p["top"])
        floors = f"levels {lowest:g} to {highest:g}" if highest > lowest else f"level {lowest:g}"
        what = f", {p['what']}" if p.get("what") else ""
        return f"{p.get('name') or 'A shop'}{what} ({floors})"
    if kind in ("escalator", "steps"):
        return f"{'Escalator' if kind == 'escalator' else 'Stairs'} from level {p['level']:g} to {p['top']:g}"
    if kind == "elevator":
        return f"Lift, levels {p['level']:g} to {p['top']:g}"
    if kind == "facility":
        name = f": {p['name']}" if p.get("name") else ""
        return f"{WAYS.get(p.get('label', ''), (p.get('label'),))[0]}{name}, level {p['level']:g}"
    return None


data = json.loads(MALL.read_text())
for feature in data["features"]:
    p = feature["properties"]
    p["base"], p["height"] = extent(p)
    p["color"] = color(p)

m = Map(center=(2.2372, 48.8906), zoom=17.3, pitch=58, bearing=-20, basemap="none")
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.positron"))

# The city flat around it (its buildings would hide the mall), its streets and places named but not its points of
# interest (the shops are the mall's)
tiles.vectors(layers=js("(l) => l.type !== 'fill-extrusion'"))
tiles.labels(layers=js("(l) => !l.id.startsWith('poi')"))

# After the vector map, as the TypeScript adds them: over it
m.js.add_extrusions(data=data, base=prop("base"), height=prop("height"), color=prop("color"))

# The shops with a name and the facilities, named over their walls
named = [
    {**f, "properties": dict(f["properties"])}
    for f in data["features"]
    if (f["properties"]["kind"] == "room" and f["properties"].get("name")) or f["properties"]["kind"] == "facility"
]
for f in named:
    p = f["properties"]
    room = p["kind"] == "room"
    p["text"] = p.get("name", "") if room else p.get("label", "")
    p["name_height"] = at(p["level"]) + (3.6 if room else 2.6)
    p["size"] = 11 if room else 10
    p["text_color"] = "#2b2f38" if room else p["color"]
m.js.add_symbols(
    data={"type": "FeatureCollection", "features": named},
    text=prop("text"),
    height=prop("name_height"),
    size=prop("size"),
    color=prop("text_color"),
    halo_color="#ffffff",
    halo_width=1.5,
    max_width=7,
)

# What a click hits: a shop, a way between floors, a facility
popup = m.new("Popup")


def tell(click):
    """The popup at the point clicked, saying what is there; away elsewhere"""
    text = click["feature"] and describe(click["feature"]["properties"])
    if text and click["lon_lat"]:
        popup.set_lon_lat(click["lon_lat"]).set_text(text).add_to(m)
    else:
        popup.remove()


m.on_click(tell)
m
