"""isard maps in Jupyter: the IGN's map engine (WebGPU, or WebGL2 where the browser has no WebGPU) as a notebook
widget (anywidget)."""

from ._data import prop, to_geojson
from ._geoplateforme import geoplateforme_wfs
from ._js import JsObject, js, ref
from ._map import Map
from ._ogcapi import ogc_features

__version__ = "2.38.1"
__all__ = ["JsObject", "Map", "geoplateforme_wfs", "js", "ogc_features", "prop", "ref", "to_geojson", "__version__"]
