"""The map widget: an isard map in a notebook, its layers set from Python."""

from __future__ import annotations

import pathlib
from collections.abc import Callable, Sequence
from typing import Any, Literal

import anywidget
import traitlets

from ._data import camel, options, to_geojson
from ._js import JsObject, to_js

Camera = dict[str, Any]
"""Where the map looks: `center` ([longitude, latitude]), `zoom`, `pitch` and `bearing` (degrees)"""


class _Unset:
    """An option not given, left out of the options (`None` given is passed on)"""

    def __repr__(self) -> str:
        return "unset"


UNSET: Any = _Unset()


class Map(anywidget.AnyWidget):
    """An isard map: the IGN's map engine in the notebook (WebGPU, or WebGL2 where the browser has no WebGPU), the
    globe or a flat map, the relief, vector tiles, 3D Tiles, point clouds, glTF models and the data of your frames.

    >>> m = Map(center=(2.35, 48.85), zoom=15, pitch=60, basemap="ign-plan")
    >>> m.add_circles(gdf, color="#e8590c", radius=6)
    >>> m
    """

    _esm = pathlib.Path(__file__).parent / "static" / "widget.js"

    #: The map's options at its creation (`GeoMapOptions` of isard, in camelCase): set by the constructor
    options = traitlets.Dict().tag(sync=True)
    #: The map's layers, the last on top: `map.add`'s options with an `id` (set them with `add_…`, `remove`)
    layers = traitlets.List().tag(sync=True)
    #: Where the map stopped last (read only): `center`, `zoom`, `pitch`, `bearing`
    camera = traitlets.Dict().tag(sync=True)
    #: The height of the map in the notebook (CSS)
    height = traitlets.Unicode("500px").tag(sync=True)

    def __init__(
        self,
        center: Sequence[float] = (2.35, 46.6),
        zoom: float = 5,
        pitch: float = 0,
        bearing: float = 0,
        basemap: str | None = None,
        height: str = "500px",
        **more: Any,
    ) -> None:
        """`basemap`: a name of isard's (`'ign-plan'`, `'ign-ortho'`, `'osm-liberty'`…); `more`: other options of
        `GeoMap.create` (`terrain`, `projection`, `sun`, `quality`…), in snake_case or camelCase"""
        settings = {"center": list(center), "zoom": zoom, "pitch": pitch, "bearing": bearing, "basemap": basemap}
        super().__init__(height=height)
        self._clicks: list[Callable[[dict[str, Any]], None]] = []
        self._ids = 0
        # The calls made before the map is shown, sent once it is there
        self._ready = False
        self._pending: list[dict[str, Any]] = []
        # The functions given to the page (`{ $callback }`), and what waits for a call's answer, by number
        self._callbacks: dict[int, Callable[..., Any]] = {}
        self._answers: dict[int, Callable[[Any], Any]] = {}
        # Dates, isard's exports and the like as the page reads them (`sun={"date": datetime(...)}`)
        self.options = to_js(self, options({**settings, **more}))
        self.on_msg(self._message)

    # Layers

    def add(self, type: str, data: Any = None, id: str | None = None, **settings: Any) -> str | JsObject:
        """Adds a layer of a kind of `map.add` (`'circles'`, `'lines'`, `'fills'`, `'extrusions'`, `'tiles3d'`,
        `'models'`…) with its options; its id, given or made, is returned. A layer of the same id is replaced."""
        if isinstance(data, JsObject):
            # Data the page holds (a handle: bytes read there, BD TOPO's buildings…): the layer made there
            return self._invoke("map", "add", ({"type": type, "data": data, **settings},), {})
        self._ids += 1
        key = id or f"{type}-{self._ids}"
        spec = {"id": key, "type": type, **options(settings)}
        if data is not None:
            spec["data"] = to_geojson(data)
        self.layers = [*(layer for layer in self.layers if layer["id"] != key), spec]
        return key

    # <api:features> made by `bun run api` from the Rust declarations: not to edit
    def add_circles(
        self,
        data: Any,
        *,
        color: str | dict[str, Any] | list[Any] | None = UNSET,
        radius: float | list[tuple[float, float]] | dict[str, Any] | list[Any] | None = UNSET,
        stroke_color: str | dict[str, Any] | list[Any] | None = UNSET,
        stroke_width: float | list[tuple[float, float]] | dict[str, Any] | list[Any] | None = UNSET,
        alignment: Literal["viewport", "map"] | None = UNSET,
        opacity: float | list[tuple[float, float]] | None = UNSET,
        min_zoom: float | None = UNSET,
        max_zoom: float | None = UNSET,
        visible: bool | None = UNSET,
        filter: Any | None = UNSET,
        time: Any | None = UNSET,
        ramp: Any | None = UNSET,
        **more: Any,
    ) -> str:
        """Discs from GeoJSON points, styled per feature

        color: CSS color (default `#000`)
        radius: CSS pixels (default 5)
        stroke_color: The stroke's CSS color (default `#fff`)
        stroke_width: CSS pixels (default 0)
        alignment: `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
            `circle-pitch-alignment`)
        opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
        min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
        max_zoom: The zoom the layer stops showing at (excluded)
        visible: Whether the layer shows at all
        filter: Features drawn; the others hidden (default all)
        time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
            time)
        ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
            theirs
        """
        given = {
            "color": color,
            "radius": radius,
            "stroke_color": stroke_color,
            "stroke_width": stroke_width,
            "alignment": alignment,
            "opacity": opacity,
            "min_zoom": min_zoom,
            "max_zoom": max_zoom,
            "visible": visible,
            "filter": filter,
            "time": time,
            "ramp": ramp,
        }
        options = {key: value for key, value in given.items() if value is not UNSET}
        return self.add("circles", data, **options, **more)

    def add_fills(
        self,
        data: Any,
        *,
        color: str | dict[str, Any] | list[Any] | None = UNSET,
        opacity: float | list[tuple[float, float]] | None = UNSET,
        min_zoom: float | None = UNSET,
        max_zoom: float | None = UNSET,
        visible: bool | None = UNSET,
        filter: Any | None = UNSET,
        time: Any | None = UNSET,
        ramp: Any | None = UNSET,
        **more: Any,
    ) -> str:
        """Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground

        color: CSS color (default `#000`)
        opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
        min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
        max_zoom: The zoom the layer stops showing at (excluded)
        visible: Whether the layer shows at all
        filter: Features drawn; the others hidden (default all)
        time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
            time)
        ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
            theirs
        """
        given = {
            "color": color,
            "opacity": opacity,
            "min_zoom": min_zoom,
            "max_zoom": max_zoom,
            "visible": visible,
            "filter": filter,
            "time": time,
            "ramp": ramp,
        }
        options = {key: value for key, value in given.items() if value is not UNSET}
        return self.add("fills", data, **options, **more)

    def add_lines(
        self,
        data: Any,
        *,
        color: str | dict[str, Any] | list[Any] | None = UNSET,
        width: float | list[tuple[float, float]] | dict[str, Any] | list[Any] | None = UNSET,
        dash: Any | None = UNSET,
        opacity: float | list[tuple[float, float]] | None = UNSET,
        min_zoom: float | None = UNSET,
        max_zoom: float | None = UNSET,
        visible: bool | None = UNSET,
        filter: Any | None = UNSET,
        time: Any | None = UNSET,
        ramp: Any | None = UNSET,
        altitude_reference: Literal["ground", "sea"] | None = UNSET,
        **more: Any,
    ) -> str:
        """Lines from GeoJSON (line strings, and polygon outlines), styled per feature

        color: CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`)
        width: CSS pixels (default 1)
        dash: Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid
        opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
        min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
        max_zoom: The zoom the layer stops showing at (excluded)
        visible: Whether the layer shows at all
        filter: Features drawn; the others hidden (default all)
        time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
            time)
        ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
            theirs
        altitude_reference: Lines in space: each point at its third coordinate, metres above the ground (`'ground'`)
            or above the sea (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from
            a roof to the street, a flight path, a cable). Without it, the lines lie on the ground (their third
            coordinates left out)
        """
        given = {
            "color": color,
            "width": width,
            "dash": dash,
            "opacity": opacity,
            "min_zoom": min_zoom,
            "max_zoom": max_zoom,
            "visible": visible,
            "filter": filter,
            "time": time,
            "ramp": ramp,
            "altitude_reference": altitude_reference,
        }
        options = {key: value for key, value in given.items() if value is not UNSET}
        return self.add("lines", data, **options, **more)

    # </api:features>

    def add_extrusions(self, data: Any, **style: Any) -> str:
        """Polygons raised: `height` (metres, or `prop("hauteur", 6)` from each feature), `base`, `color`, `roof`"""
        return self.add("extrusions", data, **style)

    def add_tiles3d(self, url: str, **style: Any) -> str:
        """A 3D Tiles tileset (`tileset.json`): `max_screen_space_error`, `opacity`"""
        return self.add("tiles3d", url=url, **style)

    def set_data(self, id: str, data: Any) -> None:
        """A layer's data, given anew (the layer kept, its data set in place)"""
        self.layers = [{**layer, "data": to_geojson(data)} if layer["id"] == id else layer for layer in self.layers]

    def remove(self, id: str) -> None:
        """Takes a layer away"""
        self.layers = [layer for layer in self.layers if layer["id"] != id]

    # Settings

    # <api:settings> made by `bun run api` from the Rust declarations: not to edit
    def set_min_zoom(self, min_zoom: float) -> None:
        """Lowest zoom the camera goes down to (default 0)"""
        self._call("setMinZoom", min_zoom)

    def get_min_zoom(self) -> JsObject:
        """Lowest zoom the camera goes down to (default 0): the map's, as a handle (`then=` gives it as plain data)"""
        return self._invoke("map", "getMinZoom", (), {})

    def set_max_zoom(self, max_zoom: float) -> None:
        """Highest zoom the camera goes up to (default 22)"""
        self._call("setMaxZoom", max_zoom)

    def get_max_zoom(self) -> JsObject:
        """Highest zoom the camera goes up to (default 22): the map's, as a handle (`then=` gives it as plain data)"""
        return self._invoke("map", "getMaxZoom", (), {})

    def set_max_pitch(self, max_pitch: float) -> None:
        """Highest pitch, degrees, up to 85 (default 70)"""
        self._call("setMaxPitch", max_pitch)

    def get_max_pitch(self) -> JsObject:
        """Highest pitch, degrees, up to 85 (default 70): the map's, as a handle (`then=` gives it as plain data)"""
        return self._invoke("map", "getMaxPitch", (), {})

    def set_background(self, background: str) -> None:
        """Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth)"""
        self._call("setBackground", background)

    # </api:settings>

    # Camera

    def fly_to(self, center: Sequence[float] | None = None, duration: float | None = None, **camera: Any) -> None:
        """A flight to a camera (`center`, `zoom`, `pitch`, `bearing`), zooming out on its way"""
        self._call("flyTo", self._camera(center, camera), duration)

    def ease_to(self, center: Sequence[float] | None = None, duration: float | None = None, **camera: Any) -> None:
        """An animated move to a camera, in `duration` milliseconds"""
        self._call("easeTo", self._camera(center, camera), duration)

    def set_camera(self, center: Sequence[float] | None = None, **camera: Any) -> None:
        """Moves the camera at once"""
        self._call("setCamera", self._camera(center, camera))

    # isard's API

    def __getattr__(self, name: str) -> Callable[..., JsObject]:
        """Any other method of isard's map (`GeoMap`), by its name in snake_case: `m.vector_tiles(style=...)`,
        `m.set_sun(date=...)`, `m.add_flow(...)`. It answers the handle of what the method gives; `then=fn` gives
        `fn` that as plain data once the page has answered"""
        if name.startswith("_"):
            raise AttributeError(name)
        return lambda *args, **kwargs: self._invoke("map", camel(name), args, kwargs)

    @property
    def js(self) -> JsObject:
        """isard's map itself, as a handle: its methods that the widget defines under the same name
        (`m.js.add_extrusions(...)` answers the layer's handle) and its properties
        (`m.js.set("hover_picking", {"layers": [layer], "radius": 4})`)"""
        return JsObject(self, "map")

    def new(self, name: str, *args: Any, **kwargs: Any) -> JsObject:
        """One of isard's classes made in the page: `m.new("Marker", draggable=True).set_lon_lat(...).add_to(m)`"""
        return self._invoke("module:isard", name, args, kwargs, construct=True)

    def module(self, name: str) -> JsObject:
        """An entry point of isard, its functions called in the page: `m.module("isard/geoplateforme").batiments3d()`"""
        return JsObject(self, f"module:{name}")

    # Events

    def on_click(self, callback: Callable[[dict[str, Any]], None]) -> None:
        """Calls `callback` with each click: `point` (pixels), `lon_lat`, and `feature` (its layer's `layer` id and
        `properties`) when one of the layers is under it"""
        self._clicks.append(callback)

    # The widget's messages

    @staticmethod
    def _camera(center: Sequence[float] | None, camera: dict[str, Any]) -> Camera:
        return {camel(k): v for k, v in {**camera, "center": list(center) if center else None}.items() if v is not None}

    def _invoke(
        self,
        target: str,
        method: str,
        args: Sequence[Any],
        kwargs: dict[str, Any],
        construct: bool = False,
        access: str | None = None,
    ) -> JsObject:
        then = kwargs.pop("then", None)
        values = [to_js(self, a) for a in args]
        if kwargs:
            values.append(to_js(self, kwargs))
        self._ids += 1
        handle = f"h{self._ids}"
        message = {"kind": "invoke", "id": self._ids, "target": target, "method": method, "args": values}
        message["handle"] = handle
        if construct:
            message["construct"] = True
        if access:
            message["access"] = access
        if then is not None:
            self._answers[self._ids] = then
            message["answer"] = True
        self._post(message)
        return JsObject(self, handle)

    def _callback(self, function: Callable[..., Any]) -> int:
        self._ids += 1
        self._callbacks[self._ids] = function
        return self._ids

    def _post(self, message: dict[str, Any]) -> None:
        if self._ready:
            self.send(message)
        else:
            self._pending.append(message)

    def _call(self, method: str, *args: Any) -> None:
        self._ids += 1
        self._post({"kind": "call", "id": self._ids, "method": method, "args": [a for a in args if a is not None]})

    def _message(self, _widget: Any, content: dict[str, Any], _buffers: Any) -> None:
        if content.get("kind") == "ready":
            self._ready = True
            for message in self._pending:
                self.send(message)
            self._pending.clear()
        if content.get("kind") == "event" and content.get("callback") in self._callbacks:
            self._callbacks[content["callback"]](*content.get("args", []))
        if content.get("kind") == "result" and content.get("id") in self._answers:
            self._answers.pop(content["id"])(content.get("value"))
        if content.get("kind") == "failed":
            print(f"isard: {content.get('message')}")
        if content.get("kind") == "click":
            click = content["click"]
            event = {"point": click.get("point"), "lon_lat": click.get("lonLat"), "feature": click.get("feature")}
            for callback in self._clicks:
                callback(event)
