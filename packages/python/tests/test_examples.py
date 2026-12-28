"""The examples' Python (examples/python) runs: each makes its map and its layers; the Géoplateforme's answers stood in
for by small frames of the same columns."""

import pathlib
import runpy

import geopandas as gpd
import pytest
from shapely.geometry import Point, box

import isard_map
from isard_map import Map

EXAMPLES = sorted((pathlib.Path(__file__).parents[3] / "examples" / "python").glob("*.py"))


def wfs(type_name, bbox, count=50_000, srs_name="EPSG:4326"):
    """A WFS layer's frame: two features within `bbox`, the columns the examples read"""
    west, south, east, north = bbox
    return gpd.GeoDataFrame(
        {
            "nom_officiel": ["A", "B"],
            "population": [12_000, 80_000],
            "hauteur": [9.5, float("nan")],
            "cleabs": ["BATIMENT0000000000000001", "BATIMENT0000000000000002"],
            "altitude_minimale_sol": [33.0, 35.5],
            "altitude_maximale_toit": [float("nan"), float("nan")],
        },
        geometry=[box(west, south, (west + east) / 2, north), Point(east, north).buffer(0.001)],
        crs=4326,
    )


@pytest.mark.parametrize("path", EXAMPLES, ids=lambda p: p.stem)
def test_an_example_makes_its_map(path, monkeypatch):
    monkeypatch.setattr(isard_map, "geoplateforme_wfs", wfs)
    # An account for the private stream (Private sources)
    monkeypatch.setenv("GEOPF_LOGIN", "login")
    monkeypatch.setenv("GEOPF_PASSWORD", "password")
    monkeypatch.setattr(isard_map, "ogc_features", lambda url, collection, **query: wfs(collection, (0, 0, 1, 1)))
    names = runpy.run_path(str(path))
    m = names["m"]

    assert isinstance(m, Map)
    assert m.options["center"]
    # Its layers, the calls of isard's API it makes once shown, or the layers of its description (`layers` among its
    # options: a map described in one object)
    assert m.layers or m._replay.messages(animated=True) or m.options.get("layers"), "nothing on the map"
    assert all("id" in layer and "type" in layer for layer in m.layers)
    assert all(message["kind"] in ("call", "invoke") for message in m._replay.messages(animated=True))
