"""`geoplateforme_wfs`: the pages it asks the WFS for, without geopandas (a stand-in keeps the features it is given)"""

from __future__ import annotations

import sys
from types import SimpleNamespace
from typing import Any
from urllib.parse import parse_qs, urlsplit

import pytest

from isard_map import _geoplateforme


def asked_pages(monkeypatch: pytest.MonkeyPatch, matched: int, at_most: int, count: int) -> tuple[list[str], int]:
    """The pages asked (first index + size) of a server of `matched` features that gives `at_most` in one answer, and
    how many features come back"""
    asked: list[str] = []

    def fetch_json(url: str) -> Any:
        query = parse_qs(urlsplit(url).query)
        start, size = int(query.get("STARTINDEX", ["0"])[0]), int(query["COUNT"][0])
        asked.append(f"{start}+{size}")
        end = min(start + min(size, at_most), matched)
        return {"numberMatched": matched, "features": [{"id": f"batiment.{i}"} for i in range(start, end)]}

    frame = SimpleNamespace(from_features=lambda features, crs: features)
    monkeypatch.setitem(sys.modules, "geopandas", SimpleNamespace(GeoDataFrame=frame))
    monkeypatch.setattr(_geoplateforme, "fetch_json", fetch_json)
    features = _geoplateforme.geoplateforme_wfs("BDTOPO_V3:batiment", (2.41, 48.84, 2.43, 48.85), count=count)
    return asked, len(features)


@pytest.mark.parametrize(
    ("matched", "at_most", "count", "pages", "received"),
    [
        (12_345, 5000, 50_000, ["0+5000", "5000+5000", "10000+2345"], 12_345),
        (20_000, 5000, 7000, ["0+5000", "5000+2000"], 7000),
        # A server whose limit is below the page asked: its own pages, none left out
        (2500, 1000, 50_000, ["0+5000", "1000+1000", "2000+500"], 2500),
        (800, 5000, 50_000, ["0+5000"], 800),
        (0, 5000, 50_000, ["0+5000"], 0),
    ],
)
def test_every_page_is_asked_whatever_the_server_s_limit(
    monkeypatch: pytest.MonkeyPatch, matched: int, at_most: int, count: int, pages: list[str], received: int
) -> None:
    assert asked_pages(monkeypatch, matched, at_most, count) == (pages, received)
