"""The IGN's Géoplateforme from Python: its WFS layers as GeoDataFrames (geopandas)."""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any
from urllib.parse import urlencode

WFS = "https://data.geopf.fr/wfs/ows"


def geoplateforme_wfs(type_name: str, bbox: Sequence[float], count: int = 5000) -> Any:
    """The features of a Géoplateforme WFS layer within `bbox` (west, south, east, north, degrees), as a GeoDataFrame in
    longitudes and latitudes: `geoplateforme_wfs("BDTOPO_V3:batiment", (2.41, 48.84, 2.43, 48.85))`. At most `count`
    features. The type names are those of its capabilities (BD TOPO, ADMIN EXPRESS…). Needs geopandas."""
    import geopandas as gpd

    west, south, east, north = bbox
    query = {
        "SERVICE": "WFS",
        "VERSION": "2.0.0",
        "REQUEST": "GetFeature",
        "TYPENAMES": type_name,
        "OUTPUTFORMAT": "application/json",
        "SRSNAME": "EPSG:4326",
        # WFS 2.0 in EPSG:4326: latitude first
        "BBOX": f"{south},{west},{north},{east},urn:ogc:def:crs:EPSG::4326",
        "COUNT": str(count),
    }
    return gpd.read_file(f"{WFS}?{urlencode(query)}")
