"""What the widget tells the page for each of `Map`'s methods and keywords, frozen in
`tests/fixtures/python-messages.json`: its options, its layers and the messages it sends once shown, per call. A
difference changes what the page is asked: when it is meant, `ISARD_RECORD=1 uv run pytest tests/test_messages.py`
records it, and the CHANGELOG says it."""

import json
import os
import pathlib
from collections.abc import Callable
from typing import Any

from isard_map import Map

FIXTURE = pathlib.Path(__file__).resolve().parents[3] / "tests" / "fixtures" / "python-messages.json"
ABOUT = (
    "What the isard-map widget tells the page for each call (its options, layers and messages), written by "
    "packages/python/tests/test_messages.py with ISARD_RECORD=1: never edited by hand."
)
DATA = {"type": "FeatureCollection", "features": []}
URL = "https://example.org/tileset.json"


#: Each case: the map's keywords, then what is done with it
CASES: dict[str, tuple[dict[str, Any], Callable[[Map], Any]]] = {
    "defaults": ({}, lambda m: None),
    "camera and basemap": (
        {"center": (2.35, 48.85), "zoom": 15, "pitch": 60, "bearing": 20, "basemap": "ign-plan"},
        lambda m: None,
    ),
    "more options": ({"terrain": "ign", "projection": "globe", "max_pitch": 80, "sun": {"time": 3}}, lambda m: None),
    "height": ({"height": "300px", "basemap": None}, lambda m: None),
    "add": ({}, lambda m: m.add("tiles3d", url=URL, id="mesh", opacity=None)),
    "add circles": ({}, lambda m: m.add_circles(DATA, color="#e8590c", stroke_width=2, radius=None)),
    "add tiles3d": ({}, lambda m: m.add_tiles3d(URL)),
    "add tiles3d styled": ({}, lambda m: m.add_tiles3d(URL, max_screen_space_error=8, opacity=0.5, geoid=True)),
    "add tiles3d more": ({}, lambda m: m.add_tiles3d(url=URL, feature_color={"property": "use"}, color=None)),
    "set data": ({}, lambda m: m.set_data(m.add_lines(DATA), {"type": "Point", "coordinates": [2, 48]})),
    "remove": ({}, lambda m: m.remove(m.add_fills(DATA))),
    "setter": ({}, lambda m: m.set_max_pitch(75)),
    "getter": ({}, lambda m: m.get_max_zoom(then=print)),
    "fly to": ({}, lambda m: m.fly_to((2.35, 48.85), zoom=16, duration=3000)),
    "question": ({}, lambda m: m.elevation_at((6.86, 45.83))),
    "add raster": ({}, lambda m: m.add_raster(url="https://example.org/{z}/{x}/{y}.png", opacity=0.5)),
    "add raster handle": ({}, lambda m: m.add_raster(m.module("isard").geoplateforme_wmts("ORTHO"))),
    "add raster handle and keywords": ({}, lambda m: m.add_raster(m.module("isard").x(), opacity=0.4, min_zoom=3)),
    "add raster answered": ({}, lambda m: m.add_raster(url="u", then=print)),
    "add models": ({}, lambda m: m.add_models(url="m.glb", instances=[{"lon_lat": (2, 48), "heading": 36}])),
    "add point cloud": ({}, lambda m: m.add_point_cloud(url="c.copc.laz", style={"color_by": "height"})),
    "add flow": ({}, lambda m: m.add_flow(fields=m.wind_fields("w.grib"), particles=4000, playing=None)),
    "add network": ({}, lambda m: m.add_network(nodes=[1, 2], edges=[0, 1], style={"width": 2})),
    "add panoramas": ({}, lambda m: m.add_panoramas(url="p.json", opacity=0.8)),
    "add projected image": ({}, lambda m: m.add_projected_image(image="i.jpg", camera={"fov": 40})),
    "add street wind": ({}, lambda m: m.add_street_wind(style_url="s.json", wind=(5, 270))),
    "add video": ({}, lambda m: m.add_video(video="t.mp4", klv="t.klv")),
    "add splats": ({}, lambda m: m.add_splats(url="s.sog", position=(2, 48, 0), before="x")),
    "any method": ({}, lambda m: m.vector_tiles(style="s.json", roofs="generated")),
    "new": ({}, lambda m: m.new("Marker", draggable=True).set_lon_lat((2, 48)).add_to(m)),
    "js": ({}, lambda m: m.js.set("hover_picking", {"layers": [], "radius": 4})),
}


def told(keywords: dict[str, Any], act: Callable[[Map], Any]) -> dict[str, Any]:
    m = Map(**keywords)
    act(m)
    return {"options": m.options, "layers": m.layers, "height": m.height, "messages": m._replay.messages(animated=True)}


def test_the_widget_tells_the_page_what_the_fixture_records():
    current = {name: told(*case) for name, case in CASES.items()}
    if os.environ.get("ISARD_RECORD"):
        text = json.dumps({"about": ABOUT, "cases": current}, indent=2, ensure_ascii=False)
        FIXTURE.write_text(text + "\n", encoding="utf-8")
    recorded = json.loads(FIXTURE.read_text(encoding="utf-8"))["cases"]

    assert current.keys() == recorded.keys()
    for name, case in current.items():
        assert json.loads(json.dumps(case)) == recorded[name], name
