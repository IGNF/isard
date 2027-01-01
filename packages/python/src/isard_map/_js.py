"""isard's API from Python: a method of the map, or of an object a call gave, called in the page (`invoke`). Each
call answers a `JsObject`, the handle of what it gave, to call further: `tiles = m.vector_tiles(style=...)`, then
`tiles.vectors(roofs="generated")`. Names in snake_case are isard's in camelCase; keyword arguments make one options
object, after the positional ones."""

from __future__ import annotations

import base64
import datetime
from collections.abc import Callable, Sequence
from typing import TYPE_CHECKING, Any

from ._data import GEOMETRIES, camel, plain, to_geojson

if TYPE_CHECKING:
    from ._map import Map

#: GeoJSON's types: a dict of one of them is data, its keys left as they are
GEOJSON = {"Feature", "FeatureCollection", *GEOMETRIES}


#: Options whose keys are names of their own (a shader's uniforms and textures, a feature's properties, a TopoJSON's
#: objects, the paths of a COLLADA's images, a service's parameters), not options
KEPT = {"uniforms", "properties", "textures", "objects", "attributes", "images", "params"}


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


def _table(value: Any) -> Any:
    """A literal's value as JSON takes it, its keys as they are"""
    if isinstance(value, dict):
        return {str(k): _table(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_table(v) for v in value]

    return plain(value)


#: Options naming layers of the map: what `m.js.add_…` or `m.add_raster` returned, not an id
LAYER_OPTIONS = {"other", "before"}
#: What of the map takes its layers in an option `layers`: elsewhere they are texts, a WMS's or those of vector tiles
TAKES_LAYERS = {"setSwipe", "hoverPicking"}


def _refuse_ids(widget: Map, value: Any, key: str) -> None:
    """An error for the id of one of the widget's layers where the page expects the layer"""
    ids = {layer["id"] for layer in widget.layers}
    for item in value if isinstance(value, (list, tuple)) else [value]:
        if isinstance(item, str) and item in ids:
            raise TypeError(
                f"isard: {key}: {item!r} is a layer's id, the layer itself is expected: add it by m.js.add_…, "
                "which returns it"
            )


def refuse_ids_of(widget: Map, method: str, args: Sequence[Any]) -> None:
    """An error for a call given, in an option `layers`, ids where the map's layers are expected"""
    if method not in TAKES_LAYERS:
        return
    for options in args:
        if isinstance(options, dict):
            _refuse_ids(widget, options.get("layers"), "layers")


def to_js(widget: Map, value: Any, key: str | None = None) -> Any:
    """A Python value as the page reads it: the map and its objects as handles, dates, functions as callbacks, frames
    as GeoJSON, columns as lists; the keys of options in camelCase (not those of data). A `datetime` without a time zone
    is taken in UTC, whatever the kernel's: a notebook gives the same map on every machine"""
    from ._map import Map

    if key in LAYER_OPTIONS:
        _refuse_ids(widget, value, key)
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
    if _numbers(value):
        # A position, a column of values, a shader layer's attribute (`data`): numbers, a missing one None
        return plain(list(value) if isinstance(value, tuple) else value)
    if key == "data" or hasattr(value, "__geo_interface__"):
        return to_geojson(value) if value is not None else None
    if hasattr(value, "tolist"):
        return plain(value)
    if isinstance(value, dict):
        if value.get("type") in GEOJSON or any(str(k).startswith("$") for k in value):
            return value
        # The keys of options in camelCase; those of uniforms (`u_level`) and of properties as they are
        # (`str`: the numbers of a point cloud's classes)
        return {(str(k) if key in KEPT else camel(str(k))): to_js(widget, v, camel(str(k))) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        if len(value) == 2 and value[0] == "literal":
            # MapLibre's expression for a value taken as it is: a table's keys are data (`{"high_veg": "#0a0"}`)
            return ["literal", _table(value[1])]
        if all(type(v) in (str, int, float, bool) for v in value):
            # A column of texts (a color per feature), without a call each
            return plain(list(value))
        return [to_js(widget, v) for v in value]
    return plain(value)


#: What names, in a value of `to_js`, something only a call made in the page finds: a handle, one of isard's exports, a
#: date, bytes, a JavaScript expression inside an option (one that is the whole option is read with the layer's own)
PAGE_REFERENCES = {"$handle", "$isard", "$date", "$bytes", "$js"}


def names_page_object(option: Any, inside: bool = False) -> bool:
    """Whether a layer's option (as `to_js` gives it) can only be read by a call made in the page. A Python function
    is refused: the page would wait for a value it does not give back"""
    if isinstance(option, dict):
        if "$callback" in option:
            raise TypeError("isard: a Python function gives a layer no value: use prop('column') or js('(p) => …')")
        if any(k in PAGE_REFERENCES and (inside or k != "$js") for k in option):
            return True
        if option.get("type") in GEOJSON:
            return False
        return any(names_page_object(v, True) for v in option.values())
    if isinstance(option, list):
        return any(names_page_object(v, True) for v in option)
    return False
