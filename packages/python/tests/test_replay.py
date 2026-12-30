"""What a new view of the map is sent again: the calls that bring it to where the map is, not every call made."""

import pytest

from isard_map import Map


def replayed(m: Map) -> list[dict]:
    """The calls a new view of the map gets"""
    sent = []
    m.send = sent.append
    m._message(m, {"kind": "ready", "view": "new"}, [])
    return sent[0]["messages"]


def names(m: Map) -> list[str]:
    return [message["method"] for message in replayed(m)]


POINT = {"type": "Point", "coordinates": [2, 48]}


def test_a_loop_setting_a_layer_data_keeps_the_last():
    m = Map()
    layer = m.add_models(url="m.glb")
    for heading in range(100):
        layer.set_data({"type": "Feature", "properties": {"heading": heading}, "geometry": POINT})
        layer.set_opacity(heading / 100)

    add, data, opacity = replayed(m)

    assert add["method"] == "addModels"
    assert data["args"][0]["properties"] == {"heading": 99}
    assert opacity["args"] == [0.99]


def test_a_map_setter_replaced_by_its_next_value_none_included():
    m = Map()
    m.set_quality("low")
    m.set_sun(azimuth=90, altitude=30)
    m.set_quality("high")
    m.set_sun()

    assert [(c["method"], c["args"]) for c in replayed(m)] == [("setQuality", ["high"]), ("setSun", [])]


def test_the_limits_of_the_camera_are_all_kept():
    m = Map()
    # The zoom stays 14: with the last limit alone, it would be 16
    m.set_max_zoom(14)
    m.set_camera(zoom=16)
    m.set_max_zoom(20)

    assert names(m) == ["setMaxZoom", "setCamera", "setMaxZoom"]


def test_a_setter_of_a_named_property_replaces_that_property_alone():
    m = Map()
    tiles = m.vector_tiles(style="s.json").vectors()
    tiles.set_paint_property("roads", "line-color", "red")
    tiles.set_paint_property("roads", "line-width", 2)
    tiles.set_paint_property("roads", "line-color", "blue")

    assert [c["args"] for c in replayed(m)[2:]] == [["roads", "line-width", 2], ["roads", "line-color", "blue"]]


def test_a_filter_replaces_that_of_the_same_style_layer_alone():
    m = Map()
    tiles = m.vector_tiles(style="s.json").vectors()
    tiles.set_filter("photos", ["==", ["get", "type"], "flat"])
    tiles.set_filter("sequences", ["has", "date"])
    tiles.set_filter("photos", None)

    assert [c["args"] for c in replayed(m)[2:]] == [["sequences", ["has", "date"]], ["photos", None]]


def test_options_set_in_part_are_kept_until_a_later_call_gives_them_all():
    m = Map()
    layer = m.add_point_cloud(url="c.copc.laz")
    layer.set_style({"point_size": 2, "edl": True})
    layer.set_style({"point_size": 3})
    assert [c["args"] for c in replayed(m)[1:]] == [[{"pointSize": 2, "edl": True}], [{"pointSize": 3}]]

    layer.set_style({"point_size": 4, "edl": False})
    assert [c["args"] for c in replayed(m)[1:]] == [[{"pointSize": 4, "edl": False}]]


def test_a_setter_whose_object_is_used_after_is_kept():
    m = Map()
    marker = m.new("Marker")
    placed = marker.set_lon_lat([2, 48])
    placed.add_to(m)
    del placed
    marker.set_lon_lat([3, 49])

    # `add_to` is called on what the first `set_lon_lat` gave
    assert names(m) == ["Marker", "setLonLat", "addTo", "setLonLat"]


def test_a_property_set_keeps_its_last_value():
    m = Map()
    m.js.set("hover_picking", {"radius": 4})
    m.js.set("hover_picking", False)

    assert [c["args"] for c in replayed(m)] == [[False]]


def test_a_layer_removed_is_not_made_again_nor_what_was_set_on_it():
    m = Map()
    kept = m.add_raster(url="a")
    layer = m.add_models(url="house.ifc", format="ifc")
    storeys = layer.get_ifc()
    storeys.show(1)
    layer.set_opacity(0.5)
    layer.remove()
    # Too late: nothing in a new view to call it on
    layer.set_opacity(1)
    storeys.show(2)
    kept.set_opacity(0.5)

    assert names(m) == ["addRaster", "setOpacity"]


def test_a_layer_another_call_refers_to_is_added_then_removed_again():
    m = Map()
    layer = m.add_raster(url="a")
    m.add_raster({"url": "b", "before": layer})
    layer.remove()

    assert names(m) == ["addRaster", "addRaster", "remove"]


def test_an_object_that_can_be_put_back_is_removed_in_a_new_view_too():
    m = Map()
    marker = m.new("Marker")
    marker.add_to(m)
    marker.remove()
    marker.add_to(m)

    assert names(m) == ["Marker", "addTo", "remove", "addTo"]


@pytest.mark.parametrize(
    ("place", "expected"),
    [
        (lambda m: m.set_camera((3, 49), 12, 0, 0), ["setCamera"]),
        # In part: what it leaves out is where the flight before it led
        (lambda m: m.set_camera(bearing=45), ["flyTo", "setCamera"]),
        (lambda m: m.fit_bounds([2, 48, 3, 49]), ["flyTo", "fitBounds"]),
        (lambda m: m.fit_bounds([2, 48, 3, 49], pitch=0, bearing=0), ["fitBounds"]),
    ],
)
def test_the_camera_placements_a_later_one_covers_are_left_out(place, expected):
    m = Map()
    m.set_first_person((2, 48), bearing=90)
    m.set_first_person()
    m.fly_to((2.35, 48.85), zoom=16, pitch=60, bearing=10, duration=3000)
    place(m)

    assert names(m) == expected


def test_a_camera_call_a_box_was_framed_from_is_kept():
    m = Map()
    # The box's center and zoom are those of a view tilted by 60 degrees
    m.set_camera(pitch=60)
    m.fit_bounds([2, 48, 3, 49])
    m.set_camera(pitch=0)

    assert names(m) == ["setCamera", "fitBounds", "setCamera"]


def test_a_setter_a_box_was_framed_by_is_kept():
    m = Map()
    m.set_orthographic(True)
    m.fit_bounds([2, 48, 3, 49])
    m.set_orthographic(False)

    assert names(m) == ["setOrthographic", "fitBounds", "setOrthographic"]


def test_leaving_the_street_level_is_kept_unless_the_whole_camera_is_set():
    m = Map()
    # Leaving puts the camera above the eye: the center alone set after keeps that zoom and pitch
    m.set_first_person((2, 48))
    m.set_first_person()
    m.set_camera((3, 49))
    m.set_first_person()

    assert names(m) == ["setFirstPerson", "setFirstPerson", "setCamera", "setFirstPerson"]


def test_a_camera_call_that_left_the_street_level_is_kept_for_the_leave_after_it():
    m = Map()
    m.set_first_person((2, 48))
    m.set_camera(bearing=90)
    # Already left by the camera call: without it, this one would move the camera up from the eye
    m.set_first_person()
    m.set_camera(bearing=45)

    assert names(m) == ["setFirstPerson", "setCamera", "setFirstPerson", "setCamera"]


def test_a_loop_entering_and_leaving_the_street_level_does_not_grow():
    m = Map()
    for step in range(50):
        m.set_first_person((step, 48))
        m.set_first_person()

    assert len(replayed(m)) <= 4


def test_the_last_move_is_played_for_the_first_view_alone():
    m = Map()
    m.fly_to((2.35, 48.85), bearing=10, curve=1.2)
    m.fit_bounds([2, 48, 3, 49], padding=20, duration=500)

    # The first move made at once: the second would stop it as it begins, and frame the box at the bearing it had then
    assert [c["args"][1:] for c in replayed(m)] == [
        [{"curve": 1.2, "duration": 0}],
        [{"padding": 20, "duration": 500}],
    ]
    # Seen already
    assert [c["args"][1:] for c in replayed(m)] == [
        [{"curve": 1.2, "duration": 0}],
        [{"padding": 20, "duration": 0}],
    ]


def test_a_loop_framing_boxes_at_other_angles_does_not_grow():
    m = Map()
    for step in range(50):
        m.set_camera(pitch=step)
        m.fit_bounds([2, 48, 3, 49])

    # The last angle the last box is framed at, and the one before, dropped with the next
    assert len(replayed(m)) <= 4


def test_a_loop_moving_the_camera_in_part_does_not_grow():
    m = Map()
    for step in range(50):
        m.set_camera(bearing=step)
        m.ease_to(zoom=10 + step / 50)

    assert [c["args"][0] for c in replayed(m)] == [{"bearing": 49}, {"zoom": 10.98}]


def test_a_call_whose_answer_is_awaited_is_sent():
    m = Map()
    answers = []
    layer = m.add_raster(url="a")
    layer.set_opacity(0.2, then=answers.append)
    layer.set_opacity(0.4)

    assert names(m) == ["addRaster", "setOpacity", "setOpacity"]


def test_calls_that_only_add_up_are_all_kept():
    m = Map()
    m.on("click", print)
    m.on("click", print)
    m.set_clock(speed=60)
    m.play()
    m.set_clock(range=[0, 1])

    assert names(m) == ["on", "on", "setClock", "play", "setClock"]
