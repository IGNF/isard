"""The IGN's Géoplateforme from Python: its WFS layers as GeoDataFrames (geopandas), asked for as isard asks for them
(`geoplateformeWfs`: the same requests, page by page)."""

from __future__ import annotations

import json
import urllib.request
from collections.abc import Sequence
from typing import Any
from urllib.parse import urlencode

WFS = "https://data.geopf.fr/wfs/ows"
#: Features asked for in one request, as isard asks
PAGE = 5000


def fetch_json(url: str) -> Any:
    """A JSON document from the Géoplateforme (the visual tests answer it from their recorded fixtures)"""
    request = urllib.request.Request(url, headers={"User-Agent": "isard-map"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def geoplateforme_wfs(type_name: str, bbox: Sequence[float], count: int = 50_000, srs_name: str = "EPSG:4326") -> Any:
    """The features of a Géoplateforme WFS layer within `bbox` (west, south, east, north, degrees), as a GeoDataFrame:
    `geoplateforme_wfs("BDTOPO_V3:batiment", (2.41, 48.84, 2.43, 48.85))`. At most `count` features, asked for 5000 at
    a time; `srs_name` the CRS of their coordinates (`"EPSG:2154"`: Lambert-93, the frame's `crs`). The type names
    are those of its capabilities (BD TOPO, ADMIN EXPRESS…). Needs geopandas."""
    import geopandas as gpd

    west, south, east, north = bbox

    def page(start: int, size: int) -> dict[str, Any]:
        query = {
            "SERVICE": "WFS",
            "VERSION": "2.0.0",
            "REQUEST": "GetFeature",
            "TYPENAMES": type_name,
            "OUTPUTFORMAT": "application/json",
            "SRSNAME": srs_name,
            # WFS 2.0 in EPSG:4326: latitude first
            "BBOX": f"{south},{west},{north},{east},urn:ogc:def:crs:EPSG::4326",
            "COUNT": str(size),
            **({"STARTINDEX": str(start)} if start > 0 else {}),
        }
        return fetch_json(f"{WFS}?{urlencode(query)}")

    first = page(0, min(PAGE, count))
    features = first.get("features", [])
    matched = first.get("numberMatched")
    # Some servers write the number as a text
    total = min(int(matched) if str(matched).strip().isdigit() else 0, count)
    # The next pages as large as the first came: the server may give fewer features than asked
    received = len(features)
    if received > 0:
        for start in range(received, total, received):
            features = features + page(start, min(received, total - start)).get("features", [])
    # Pages may overlap where the server's order shifts: each feature once, by its id
    seen: set[Any] = set()
    unique = [f for f in features if f.get("id") is None or not (f["id"] in seen or seen.add(f["id"]))]
    return gpd.GeoDataFrame.from_features(unique, crs=srs_name)
