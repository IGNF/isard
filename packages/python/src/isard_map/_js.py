"""isard's API from Python: a method of the map, or of an object a call gave, called in the page (`invoke`). Each
call answers a `JsObject`, the handle of what it gave, to call further: `tiles = m.vector_tiles(style=...)`, then
`tiles.vectors(roofs="generated")`. Names in snake_case are isard's in camelCase; keyword arguments make one options
object, after the positional ones."""

from __future__ import annotations

import base64
import datetime
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from ._data import camel, plain, to_geojson

if TYPE_CHECKING:
    from ._map import Map

#: GeoJSON's types: a dict of one of them is data, its keys left as they are
GEOJSON = {
    "Feature",
    "FeatureCollection",
    "Point",
    "MultiPoint",
    "LineString",
    "MultiLineString",
    "Polygon",
    "MultiPolygon",
    "GeometryCollection",
}


#: Options whose keys are names of their own (a shader's uniforms and textures, a feature's properties, a TopoJSON's
#: objects), not options
KEPT = {"uniforms", "properties", "textures", "objects", "attributes"}


def js(code: str) -> dict[str, str]:
    """A JavaScript expression run in the page, `isard` and `map` in its scope: a filter of style layers
    (`js("(l) => l.type === 'fill-extrusion'")`), a callback"""
    return {"$js": code}


def ref(path: str) -> dict[str, str]:
    """One of isard's exports: `ref("isStreet")`, `ref("OPENFREEMAP_STYLES.liberty")`,
    `ref("isard/geoplateforme:batiments3d")`"""
    return {"$isard": path}


class JsObject:
    """An object of the page: what a call gave (a layer, a vector tile source, a marker), kept under its handle"""

    def __init__(self, widget: Map, handle: str) -> None:
        self._widget = widget
        self._handle = handle

    def __getattr__(self, name: str) -> Callable[..., JsObject]:
        if name.startswith("_"):
            raise AttributeError(name)
        return lambda *args, **kwargs: self._widget._invoke(self._handle, camel(name), args, kwargs)

    def get(self, name: str) -> JsObject:
        """A property of the object, as a handle: `model.get("storeys").at(0).load()`"""
        return self._widget._invoke(self._handle, camel(name), (), {}, access="get")

    def set(self, name: str, value: Any) -> None:
        """Sets a property of the object: `m.js.set("hover_picking", {"layers": [layer]})`"""
        self._widget._invoke(self._handle, camel(name), (value,), {}, access="set")

    def value(self, then: Callable[[Any], None]) -> None:
        """The object as plain data (numbers, strings, lists and dicts, its functions left out), given to `then` once
        the page has answered: `model.get("place").value(then=lambda place: print(place["elevation"]))`"""
        self._widget._invoke(self._handle, "", (), {"then": then}, access="value")

    def __repr__(self) -> str:
        return f"<isard object {self._handle}>"


def _numbers(value: Any) -> bool:
    """Whether a value is a flat sequence of numbers, not empty (a list, a tuple, a NumPy array of one dimension)"""
    if getattr(value, "ndim", None) == 1 and getattr(getattr(value, "dtype", None), "kind", None) in ("f", "i", "u"):
        return True

    return (
        isinstance(value, (list, tuple))
        and len(value) > 0
        and all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in value)
    )


def to_js(widget: Map, value: Any, key: str | None = None) -> Any:
    """A Python value as the page reads it: the map and its objects as handles, dates, functions as callbacks, frames
    as GeoJSON, columns as lists; the keys of options in camelCase (not those of data). A `datetime` without a time zone
    is taken in UTC, whatever the kernel's: a notebook gives the same map on every machine"""
    from ._map import Map

    if isinstance(value, Map):
        return {"$handle": "map"}
    if isinstance(value, JsObject):
        return {"$handle": value._handle}
    if isinstance(value, (bytes, bytearray, memoryview)):
        return {"$bytes": base64.b64encode(bytes(value)).decode("ascii")}
    if isinstance(value, datetime.datetime):
        moment = value if value.tzinfo else value.replace(tzinfo=datetime.UTC)
        return {"$date": moment.isoformat()}
    if callable(value):
        return {"$callback": widget._callback(value)}
    if key == "data" and _numbers(value):
        # A shader layer's attribute: its numbers as they are
        return plain(value)
    if key == "data" or hasattr(value, "__geo_interface__"):
        return to_geojson(value) if value is not None else None
    if hasattr(value, "tolist"):
        return plain(value)
    if isinstance(value, dict):
        if value.get("type") in GEOJSON or any(k.startswith("$") for k in value):
            return value
        # The keys of options in camelCase; those of uniforms (`u_level`) and of properties as they are
        return {(k if key in KEPT else camel(k)): to_js(widget, v, camel(k)) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [to_js(widget, v) for v in value]
    return value
