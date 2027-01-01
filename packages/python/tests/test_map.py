"""The widget's state as the map gets it: options, layers, data, calls and clicks."""

import json

import geopandas as gpd
import numpy as np
import pytest
from shapely.geometry import Point

import isard_map
from isard_map import Map, prop, to_geojson
from isard_map._js import to_js


def shown(m: Map) -> list[dict]:
    """The map shown: the messages sent to the page from then on"""
    sent = []
    m.send = sent.append
    m._message(m, {"kind": "ready", "view": "first"}, [])
    sent.clear()
    return sent


def test_options_in_camel_case_without_the_unset():
    m = Map(center=(2.35, 48.85), zoom=15, pitch=60, basemap="ign-plan", max_pitch=80)

    assert m.options == {
        "center": [2.35, 48.85],
        "zoom": 15,
        "pitch": 60,
        "bearing": 0,
        "basemap": "ign-plan",
        "maxPitch": 80,
    }


def test_layers_added_replaced_and_removed_in_order():
    m = Map()
    a = m.add_circles({"type": "FeatureCollection", "features": []}, color="#e8590c", stroke_width=2)
    b = m.add("tiles3d", url="https://example.org/tileset.json", id="mesh")

    assert [layer["id"] for layer in m.layers] == [a, "mesh"]
    assert m.layers[0] == {
        "id": a,
        "type": "circles",
        "color": "#e8590c",
        "strokeWidth": 2,
        "data": {"type": "FeatureCollection", "features": []},
    }

    # The same id: replaced, now on top
    m.add_lines({"type": "FeatureCollection", "features": []}, id=a)
    assert [layer["id"] for layer in m.layers] == [b, a]
    assert m.layers[1]["type"] == "lines"

    m.remove(b)
    assert [layer["id"] for layer in m.layers] == [a]


def test_a_layer_data_set_again_keeps_its_options():
    m = Map()
    key = m.add_circles({"type": "FeatureCollection", "features": []}, radius=6)
    point = {"type": "Feature", "properties": {}, "geometry": {"type": "Point", "coordinates": [2, 48]}}

    m.set_data(key, point)

    assert m.layers[0]["data"] == point
    assert m.layers[0]["radius"] == 6


def test_a_geodataframe_in_longitudes_and_latitudes():
    frame = gpd.GeoDataFrame({"name": ["IGN"]}, geometry=[Point(652000, 6860000)], crs=2154)
    data = to_geojson(frame)
    [feature] = data["features"]

    assert feature["properties"]["name"] == "IGN"
    lon, lat = feature["geometry"]["coordinates"]
    assert 2.3 < lon < 2.5 and 48.8 < lat < 48.9


def test_no_geojson_in_a_list():
    with pytest.raises(TypeError):
        to_geojson([1, 2])


def test_camera_calls_sent_as_the_page_reads_them_once_the_map_is_there():
    m = Map()
    sent = []
    m.send = sent.append

    m.fly_to(center=(2.35, 48.85), zoom=16, pitch=60, duration=3000)
    assert sent == []
    m._message(m, {"kind": "ready", "view": "first"}, [])
    m.set_camera(bearing=45)

    replay, camera = sent
    assert replay["kind"] == "replay" and replay["view"] == "first"
    fly = replay["messages"][0]
    assert fly["kind"] == "call" and fly["method"] == "flyTo"
    assert fly["args"] == [{"zoom": 16, "pitch": 60, "center": [2.35, 48.85]}, {"duration": 3000}]
    assert camera["method"] == "setCamera" and camera["args"] == [{"bearing": 45}]


def test_a_map_shown_again_gets_every_call_made_before_in_order():
    m = Map()
    m.add_raster(url="https://example.org/{z}/{x}/{y}.png")
    sent = shown(m)
    m.set_camera(bearing=45)
    sent.clear()

    m._message(m, {"kind": "ready", "view": "second"}, [])

    [replay] = sent
    assert replay["view"] == "second"
    assert [message["method"] for message in replay["messages"]] == ["addRaster", "setCamera"]


def test_what_went_wrong_in_the_page_printed_and_a_failed_call_forgotten(capsys):
    m = Map()
    shown(m)
    answers = []
    m.elevation_at([6.86, 45.83], then=answers.append)
    asked = m._ids

    m._message(m, {"kind": "failed", "id": asked, "message": "no relief"}, [])
    m._message(m, {"kind": "result", "id": asked, "value": 4806.3}, [])
    m._message(m, {"kind": "error", "message": "no WebGPU"}, [])

    assert capsys.readouterr().out == "isard: no relief\nisard: no WebGPU\n"
    assert answers == []


def test_camera_options_taken_as_keywords():
    m = Map()
    sent = shown(m)

    m.fit_bounds([2, 48, 3, 49], max_zoom=15, padding={"top": 100}, fly=True)
    m.set_first_person((2.35, 48.85), bearing=90)
    m.set_first_person()

    assert sent[0]["method"] == "fitBounds"
    assert sent[0]["args"] == [[2, 48, 3, 49], {"maxZoom": 15, "padding": {"top": 100}, "fly": True}]
    assert sent[1]["args"] == [{"lonLat": [2.35, 48.85], "bearing": 90}]
    assert sent[2]["method"] == "setFirstPerson" and sent[2]["args"] == []


def test_clicks_told_to_the_callbacks():
    m = Map()
    clicks = []
    m.on_click(clicks.append)

    feature = {"layer": "circles-1", "properties": {"name": "IGN"}}
    m._message(m, {"kind": "click", "click": {"point": [10, 20], "lonLat": [2.4, 48.8], "feature": feature}}, [])
    m._message(m, {"kind": "moveend"}, [])

    assert clicks == [{"point": [10, 20], "lon_lat": [2.4, 48.8], "feature": feature}]


def test_an_option_read_from_the_properties():
    m = Map()
    m.add_extrusions({"type": "FeatureCollection", "features": []}, height=prop("hauteur", 6), color="#d0d0d0")

    assert m.layers[0]["height"] == {"property": "hauteur", "default": 6}
    assert prop("name") == {"property": "name"}


def test_values_of_a_column_as_numbers_or_none():
    frame = gpd.GeoDataFrame(
        {"hauteur": [12.0, float("nan")]}, geometry=[Point(2.4, 48.8), Point(2.41, 48.8)], crs=4326
    )
    m = Map()
    m.add_extrusions(frame, ramp=[[0, "#fde0c5"], [45, "#6c2167"]], values=frame.hauteur)

    assert m.layers[0]["values"] == [12.0, None]


def test_isard_api_invoked_on_handles_with_references():
    import datetime

    from isard_map import js, ref

    m = Map()
    sent = shown(m)

    tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
    tiles.vectors(roofs="generated", layers=js("(l) => l.type === 'fill-extrusion'"))
    m.set_sun(date=datetime.datetime(2026, 6, 21, 17, 15))
    seen = []
    m.on("hoverfeature", seen.append)
    marker = m.new("Marker", draggable=True)
    marker.set_lon_lat([2.4, 48.8]).add_to(m)

    first, second, sun, on, new, lon_lat, add_to = sent
    assert first["target"] == "map" and first["method"] == "vectorTiles"
    assert first["args"] == [{"style": {"$isard": "OPENFREEMAP_STYLES.liberty"}}]
    assert second["target"] == first["handle"] and second["method"] == "vectors"
    assert second["args"] == [{"roofs": "generated", "layers": {"$js": "(l) => l.type === 'fill-extrusion'"}}]
    assert sun["args"] == [{"date": {"$date": "2026-06-21T17:15:00+00:00"}}]
    callback = on["args"][1]["$callback"]
    assert new["target"] == "module:isard" and new["construct"] and new["args"] == [{"draggable": True}]
    assert lon_lat["target"] == new["handle"] and add_to["args"] == [{"$handle": "map"}]

    # The page calls the function back
    m._message(m, {"kind": "event", "callback": callback, "args": [{"hit": None}]}, [])
    assert seen == [{"hit": None}]


def test_an_answer_given_to_then():
    m = Map()
    shown(m)
    answers = []

    m.elevation_at([6.86, 45.83], then=answers.append)
    m._message(m, {"kind": "result", "id": m._ids, "value": 4806.3}, [])

    assert answers == [4806.3]


def test_an_object_as_plain_data_given_to_then():
    m = Map()
    sent = shown(m)
    places = []

    place = m.add_models(url="house.ifc", format="ifc").get_ifc().get("place")
    place.value(then=places.append)
    m._message(m, {"kind": "result", "id": m._ids, "value": {"lonLat": [2.35, 48.85], "elevation": 35}}, [])

    *_, get, value = sent
    assert value["target"] == get["handle"] and value["access"] == "value" and value["answer"]
    assert places == [{"lonLat": [2.35, 48.85], "elevation": 35}]


def test_ogc_features_follows_the_next_links(monkeypatch):
    """The query as isard asks it (spaces as %20), the pages followed by their relative next links, the CRS kept"""
    import isard_map._ogcapi as ogcapi

    asked = []

    def fetch_json(url):
        asked.append(url)
        page = len(asked) - 1
        point = {"type": "Point", "coordinates": [5 + page, 51]}
        return {
            "type": "FeatureCollection",
            "features": [{"type": "Feature", "properties": {"n": page}, "geometry": point}],
            "links": [{"rel": "next", "href": f"items?page={page + 1}"}] if page < 2 else [],
        }

    monkeypatch.setattr(ogcapi, "fetch_json", fetch_json)
    frame = isard_map.ogc_features(
        "https://example.org/ogc/", "castles", bbox=(5, 51, 6, 52), filter="region = 'Mosel'", page_size=1
    )

    assert asked[0] == (
        "https://example.org/ogc/collections/castles/items?f=json&limit=1&bbox=5%2C51%2C6%2C52"
        "&filter=region%20%3D%20%27Mosel%27&filter-lang=cql2-text"
    )
    assert asked[1:] == [
        "https://example.org/ogc/collections/castles/items?page=1",
        "https://example.org/ogc/collections/castles/items?page=2",
    ]
    assert list(frame["n"]) == [0, 1, 2]
    assert frame.crs == "EPSG:4326"


def test_a_shader_layer_attributes_as_numbers_their_names_kept():
    m = Map()
    sent = shown(m)

    m.add_shader_layer(
        code="",
        anchor=(2.35, 48.85),
        attributes={"corner_xy": {"data": [0, 0.5, 1], "size": 1, "instanced": True}},
        uniforms={"tallest": 212},
    )

    (options,) = sent[-1]["args"]
    assert options["attributes"] == {"corner_xy": {"data": [0, 0.5, 1], "size": 1, "instanced": True}}
    assert options["uniforms"] == {"tallest": 212}


def test_a_layer_option_naming_an_object_of_the_page_makes_the_layer_there():
    from isard_map import ref

    m = Map()
    sent = shown(m)
    raster = m.add_raster(url="https://example.org/{z}/{x}/{y}.png")

    layer = m.add_tiles3d("https://example.org/tileset.json", opacity=None, drape={"raster": raster})

    assert m.layers == []
    assert sent[-1]["method"] == "add"
    assert sent[-1]["args"] == [
        {"type": "tiles3d", "url": "https://example.org/tileset.json", "drape": {"raster": {"$handle": raster._handle}}}
    ]
    assert sent[-1]["handle"] == layer._handle

    data = {"type": "FeatureCollection", "features": []}
    m.add_lines(data, before=raster, stroke_ramp=ref("RAMPS.heat"))
    (lines,) = sent[-1]["args"]
    assert lines == {
        "type": "lines",
        "data": data,
        "before": {"$handle": raster._handle},
        "strokeRamp": {"$isard": "RAMPS.heat"},
    }

    # It is not one of the notebook's own layers, which have an id and may have values
    with pytest.raises(ValueError, match="takes no id"):
        m.add_lines(data, id="mine", before=raster)
    with pytest.raises(ValueError, match="takes no values"):
        m.add_lines(data, values=[1, 2], before=raster)


def test_a_python_function_is_not_a_layer_option():
    m = Map()

    with pytest.raises(TypeError, match="prop"):
        m.add_circles({"type": "FeatureCollection", "features": []}, radius=lambda properties: 3)


def test_the_keys_of_nested_options_in_camel_case_those_of_names_kept():
    m = Map()
    mask = {"type": "Polygon", "coordinates": [[[2, 48], [3, 48], [3, 49], [2, 48]]]}

    m.add(
        "custom", clip_box={"min_height": 2, "polygons": mask}, uniforms={"u_level": 1}, classes={6: {"line_width": 2}}
    )

    [layer] = m.layers
    assert layer["clipBox"] == {"minHeight": 2, "polygons": mask}
    assert layer["uniforms"] == {"u_level": 1}
    assert layer["classes"] == {"6": {"lineWidth": 2}}


def test_a_missing_number_in_a_list_is_none():
    m = Map()
    m.add_circles(
        {"type": "FeatureCollection", "features": []}, radius=[1.0, float("nan")], style={"a": [float("nan")]}
    )

    assert m.layers[0]["radius"] == [1.0, None]
    assert m.layers[0]["style"] == {"a": [None]}


@pytest.mark.parametrize("given", [lambda g: g, json.dumps], ids=["dict", "JSON"])
def test_a_geometry_alone_is_made_a_feature(given):
    point = {"type": "Point", "coordinates": [2, 48]}
    several = {"type": "GeometryCollection", "geometries": [point]}

    assert to_geojson(given(point)) == {"type": "Feature", "properties": {}, "geometry": point}
    assert to_geojson(given(several))["geometry"] == several


def test_a_layer_that_is_not_there_is_an_error():
    m = Map()
    key = m.add_circles({"type": "FeatureCollection", "features": []})

    with pytest.raises(KeyError, match="no layer 'mesh'"):
        m.set_data("mesh", {"type": "FeatureCollection", "features": []})
    with pytest.raises(KeyError, match="no layer 'mesh'"):
        m.remove("mesh")
    # A handle has methods of its own
    with pytest.raises(TypeError, match="remove"):
        m.remove(m.add_raster(url="u"))
    assert [layer["id"] for layer in m.layers] == [key]


def test_the_keys_of_a_literal_table_and_of_images_are_data():
    m = Map()
    table = ["get", ["get", "class"], ["literal", {"high_veg": "#0a0", "low_veg": "#8f8"}]]

    m.add_circles({"type": "Point", "coordinates": [2.35, 48.85]}, color=table)
    assert m.layers[-1]["color"] == table

    numbers = to_js(m, ["literal", {"b": np.int64(3), "c_d": np.array([1, 2])}])

    assert json.dumps(numbers) == '["literal", {"b": 3, "c_d": [1, 2]}]'

    kept = to_js(m, {"images": {"textures/wall_brick.jpg": b"\x01"}, "params": {"cql_filter": "a_b = 1"}})

    assert kept == {"images": {"textures/wall_brick.jpg": {"$bytes": "AQ=="}}, "params": {"cql_filter": "a_b = 1"}}


PLACE = {"type": "Point", "coordinates": [2.35, 48.85]}


@pytest.mark.parametrize("option", ["layers", "other"])
def test_a_swipe_given_the_id_of_a_layer_is_refused(option):
    m = Map()
    buildings = m.add_extrusions(PLACE)

    with pytest.raises(TypeError, match=r"m\.js\.add_"):
        m.set_swipe(position=400, **{option: [buildings]})
    with pytest.raises(TypeError, match=r"m\.js\.add_"):
        m.js.set("hover_picking", {"layers": [buildings]})
    with pytest.raises(TypeError, match="before"):
        m.add_fills(PLACE, before=buildings)


def test_a_service_s_layers_are_texts():
    m = Map()
    m.add_extrusions(PLACE, id="building")
    m.js.add_raster(layers=["ROADS"])
    # Though one of the map's layers has it as its id
    m.js.add_raster(layers=["building"])
    m.add_street_wind(speed=5, layers=["building"])
