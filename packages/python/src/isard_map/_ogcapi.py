"""The OGC APIs from Python: a collection of OGC API - Features as a GeoDataFrame (geopandas), asked for as isard asks
for it (`ogcFeatures`: the same requests, page by page along their `next` links)."""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any
from urllib.parse import quote, urlencode, urljoin

from ._geoplateforme import fetch_json


def ogc_features(
    url: str,
    collection: str,
    bbox: Sequence[float] | None = None,
    filter: str | None = None,
    filter_lang: str = "cql2-text",
    crs: str | None = None,
    properties: Sequence[str] | None = None,
    count: int = 10_000,
    page_size: int = 1000,
) -> Any:
    """The features of a collection of an OGC API - Features service (`url` its landing page) as a GeoDataFrame:
    `ogc_features("https://ogc-api.nrw.de/lika/v1", "verwaltungseinheit", filter="ueboname = 'Kleve'")`. `bbox` (west,
    south, east, north, degrees) and `filter` (CQL2, Part 3) select them; `crs` (a URI, Part 2) the CRS of their
    coordinates, the frame's `crs`. At most `count` features, the pages followed by their `next` links. Needs
    geopandas."""
    import geopandas as gpd

    query = {
        "f": "json",
        "limit": str(max(1, min(page_size, count))),
        **({"bbox": ",".join(str(v) for v in bbox)} if bbox else {}),
        **({"filter": filter, "filter-lang": filter_lang} if filter else {}),
        **({"crs": crs} if crs else {}),
        **({"properties": ",".join(properties)} if properties else {}),
    }
    # Spaces as %20, not +: a server re-encodes a + in its next link (%2B), which breaks the filter past one page
    page_url: str | None = (
        f"{url.rstrip('/')}/collections/{quote(collection)}/items?{urlencode(query, quote_via=quote)}"
    )
    features: list[Any] = []
    while page_url and len(features) < count:
        page = fetch_json(page_url)
        found = page.get("features", [])
        features += found
        link = next((link for link in page.get("links", []) if link.get("rel") == "next"), None)
        # An empty page ends it whatever its links say
        page_url = urljoin(page_url, link["href"]) if link and found else None
    return gpd.GeoDataFrame.from_features(features[:count], crs=crs or "EPSG:4326")
