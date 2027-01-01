"""The map widget: an isard map in a notebook, its layers set from Python."""

from __future__ import annotations

import pathlib
import weakref
from collections.abc import Callable, Sequence
from typing import Any

import anywidget
import traitlets

from ._data import camel, options, plain, to_geojson
from ._js import JsObject, names_page_object, refuse_ids_of, to_js
from ._map_api import MapApi
from ._replay import Replay


class Map(MapApi, anywidget.AnyWidget):
    """An isard map: the IGN's map engine in the notebook (WebGPU), the globe or a flat map, the relief, vector
    tiles, 3D Tiles, point clouds, glTF models and the data of your frames.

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

    def _start(self, settings: dict[str, Any]) -> None:
        """The widget's state, once made by the constructor (`MapApi.__init__`, from isard's `GeoMapOptions`): the
        options it was given, those left as None out"""
        self._clicks: list[Callable[[dict[str, Any]], None]] = []
        self._ids = 0
        # The functions given to the page (`{ $callback }`), and what waits for a call's answer, by number
        self._callbacks: dict[int, Callable[..., Any]] = {}
        self._answers: dict[int, Callable[[Any], Any]] = {}
        # The page's objects the notebook holds, by handle, and those of the layers removed
        self._objects: weakref.WeakValueDictionary[str, JsObject] = weakref.WeakValueDictionary()
        self._gone: weakref.WeakSet[JsObject] = weakref.WeakSet()
        # The calls sent again to each view of the map as it is shown (a cell run again, the page reloaded), which makes
        # its map anew
        self._replay = Replay(held=self._objects.__contains__, awaited=self._answers.__contains__)
        # Whether a view was shown: before, there is nobody to send to
        self._shown = False
        # Dates, isard's exports and the like as the page reads them (`sun={"date": datetime(...)}`)
        self.options = to_js(self, options(settings))
        self.on_msg(self._message)

    # Layers

    def add(self, type: str, data: Any = None, id: str | None = None, **settings: Any) -> str | JsObject:
        """Adds a layer of a kind of `map.add` (`'circles'`, `'lines'`, `'fills'`, `'extrusions'`, `'tiles3d'`,
        `'models'`…) with its options; its id, given or made, is returned. A layer of the same id is replaced.
        With `data` the page holds (a handle), or an option that names one of its objects (`before=layer`,
        `drape={"raster": layer}`, a `ref`), the layer itself is returned, which has no id."""
        values = settings.pop("values", None)
        given = {camel(k): to_js(self, v, camel(k)) for k, v in settings.items() if v is not None}
        # (Every option looked at: a Python function is refused in any of them)
        in_page = [names_page_object(option) for option in given.values()]
        if isinstance(data, JsObject) or any(in_page):
            if id is not None:
                raise ValueError("isard: a layer of an object the page holds takes no id: keep the layer returned")
            if values is not None:
                raise ValueError("isard: a layer of an object the page holds takes no values")
            # Bytes read there, BD TOPO's buildings, a raster draped…: the layer made there
            source = {} if data is None else {"data": data}
            return self._invoke("map", "add", ({"type": type, **source, **given},), {})
        self._ids += 1
        key = id or f"{type}-{self._ids}"
        spec = {"id": key, "type": type, **given}
        if values is not None:
            spec["values"] = plain(values)
        if data is not None:
            spec["data"] = to_geojson(data)
        self.layers = [*(layer for layer in self.layers if layer["id"] != key), spec]
        return key

    def set_data(self, id: str, data: Any) -> None:
        """A layer's data, given anew (the layer kept, its data set in place); a `KeyError` for an id not on the map"""
        self._check_layer(id, "set_data(data)")
        self.layers = [{**layer, "data": to_geojson(data)} if layer["id"] == id else layer for layer in self.layers]

    def remove(self, id: str) -> None:
        """Takes a layer away; a `KeyError` for an id not on the map"""
        self._check_layer(id, "remove()")
        self.layers = [layer for layer in self.layers if layer["id"] != id]

    def _check_layer(self, id: str, method: str) -> None:
        """An error when `id` names none of the notebook's layers; `method`: what a handle is asked instead"""
        if isinstance(id, JsObject):
            raise TypeError(f"isard: a layer the page holds has no id: call its own {method}")
        if all(layer["id"] != id for layer in self.layers):
            raise KeyError(f"isard: no layer {id!r} on the map")

    # isard's API

    def __getattr__(self, name: str) -> Callable[..., JsObject]:
        """Any other method of isard's map (`GeoMap`), by its name in snake_case: `m.vector_tiles(style=...)`,
        `m.add_control(...)`, `m.pick_feature(...)`. It answers the handle of what the method gives; `then=fn` gives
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
        refuse_ids_of(self, method, [*args, kwargs])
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
        result = JsObject(self, handle)
        self._objects[handle] = result
        self._post(message)
        return result

    def _callback(self, function: Callable[..., Any]) -> int:
        self._ids += 1
        self._callbacks[self._ids] = function
        return self._ids

    def _post(self, message: dict[str, Any]) -> None:
        self._record(message)
        if self._shown:
            self.send(message)

    def _record(self, message: dict[str, Any]) -> None:
        """Keeps a call for the next views, unless it is about a layer removed: a new view does not have it"""
        target = message.get("target")
        if self._objects.get(target) in self._gone:
            self._gone.add(self._objects[message["handle"]])
            return
        if message["method"] == "remove" and not message["args"]:
            gone = self._replay.remove(target)
            if gone is not None:
                self._gone.update(self._objects[handle] for handle in gone if handle in self._objects)
                return
        self._replay.add(message)

    def _call(self, method: str, *args: Any) -> None:
        self._ids += 1
        # Dates, isard's exports and the like as the page reads them (`set_sun(date=datetime(...))`)
        refuse_ids_of(self, method, args)
        args = [to_js(self, a) for a in args if a is not None]
        self._post({"kind": "call", "id": self._ids, "method": method, "args": args})

    def _message(self, _widget: Any, content: dict[str, Any], _buffers: Any) -> None:
        if content.get("kind") == "ready":
            calls = self._replay.messages(animated=not self._shown)
            self._shown = True
            self.send({"kind": "replay", "view": content.get("view"), "messages": calls})
        if content.get("kind") == "event" and content.get("callback") in self._callbacks:
            self._callbacks[content["callback"]](*content.get("args", []))
        if content.get("kind") == "result" and content.get("id") in self._answers:
            self._answers.pop(content["id"])(content.get("value"))
        if content.get("kind") == "failed":
            self._answers.pop(content.get("id"), None)
            print(f"isard: {content.get('message')}")
        if content.get("kind") == "error":
            print(f"isard: {content.get('message')}")
        if content.get("kind") == "click":
            click = content["click"]
            event = {"point": click.get("point"), "lon_lat": click.get("lonLat"), "feature": click.get("feature")}
            for callback in self._clicks:
                callback(event)
