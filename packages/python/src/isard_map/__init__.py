"""isard maps in Jupyter: the IGN's WebGL2 map engine as a notebook widget (anywidget)."""

from ._data import prop, to_geojson
from ._geoplateforme import geoplateforme_wfs
from ._map import Map

__version__ = "0.1.0"
__all__ = ["Map", "geoplateforme_wfs", "prop", "to_geojson", "__version__"]
