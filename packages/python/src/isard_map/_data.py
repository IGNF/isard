"""The layers' data and options as the map takes them: GeoJSON in longitudes and latitudes, options in camelCase."""

from __future__ import annotations

import json
import math
import re
from typing import Any

#: GeoJSON's geometries
GEOMETRIES = {
    "Point",
    "MultiPoint",
    "LineString",
    "MultiLineString",
    "Polygon",
    "MultiPolygon",
    "GeometryCollection",
}


def _with_feature(data: Any) -> Any:
    """GeoJSON as a layer takes it: a geometry alone made the geometry of a feature, anything else as it is"""
    if isinstance(data, dict) and data.get("type") in GEOMETRIES:
        return {"type": "Feature", "properties": {}, "geometry": data}
    return data


def to_geojson(data: Any) -> dict[str, Any]:
    """A layer's data as GeoJSON: a dict as it is, a JSON string read, anything with `__geo_interface__` (a
    GeoDataFrame, a GeoSeries, a shapely geometry) taken through it, a frame with a CRS first brought to WGS 84. A
    geometry alone is made a feature."""
    if isinstance(data, dict):
        return _with_feature(data)
    if isinstance(data, str):
        return _with_feature(json.loads(data))
    if getattr(data, "crs", None) is not None and hasattr(data, "to_crs"):
        data = data.to_crs(4326)
    interface = getattr(data, "__geo_interface__", None)
    if interface is None:
        raise TypeError(f"isard: no GeoJSON in a {type(data).__name__} (a dict, a JSON string or __geo_interface__)")
    # Through JSON: plain values only (numpy numbers, timestamps written as the frame's to_json writes them)
    return _with_feature(json.loads(json.dumps(interface, default=str)))


def prop(name: str, default: Any = None) -> dict[str, Any]:
    """An option read from each feature's properties: `height=prop("hauteur", 6)`, `default` where a feature has none"""
    return {"property": name} if default is None else {"property": name, "default": default}


def camel(name: str) -> str:
    """`stroke_color` as the map names it: `strokeColor`"""
    return re.sub(r"_([a-z0-9])", lambda m: m.group(1).upper(), name)


def plain(value: Any) -> Any:
    """A value as JSON takes it: a column or an array a list (`tolist`), a missing number (NaN) None"""
    if hasattr(value, "tolist"):
        value = value.tolist()
    if isinstance(value, list):
        # Whole columns: the numbers and texts, most of them, without a call each
        return [v if type(v) in (int, str, bool) or (type(v) is float and v == v) else plain(v) for v in value]
    return None if isinstance(value, float) and math.isnan(value) else value


def options(values: dict[str, Any]) -> dict[str, Any]:
    """A layer's or the map's options in camelCase, those left as None out, columns and arrays as lists"""
    return {camel(k): plain(v) for k, v in values.items() if v is not None}
