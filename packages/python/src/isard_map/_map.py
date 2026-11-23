"""The map widget: an isard map in a notebook, its layers set from Python."""

from __future__ import annotations

import pathlib
from collections.abc import Callable, Sequence
from typing import Any

import anywidget
import traitlets

from ._data import camel, options, to_geojson
from ._js import JsObject, to_js

Camera = dict[str, Any]
"""Where the map looks: `center` ([longitude, latitude]), `zoom`, `pitch` and `bearing` (degrees)"""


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

    def add_circles(self, data: Any, **style: Any) -> str:
        """Points as circles: `color`, `radius`, `stroke_color`, `stroke_width`, `opacity`"""
        return self.add("circles", data, **style)

    def add_lines(self, data: Any, **style: Any) -> str:
        """Lines (and the rings of polygons): `color`, `width`, `opacity`"""
        return self.add("lines", data, **style)

    def add_fills(self, data: Any, **style: Any) -> str:
        """Polygons filled: `color`, `opacity`"""
        return self.add("fills", data, **style)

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
