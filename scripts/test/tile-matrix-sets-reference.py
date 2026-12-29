"""Where the tile matrix sets' documents place their matrices, as other tools read them: the reference isard's reader is
checked against (tests/fixtures/tile-matrix-sets/reference.json, taken by scripts/test/tile-matrix-sets-fixture.ts).

    uv run --no-project --with morecantile==7.1.0 --with owslib==0.36.0 python scripts/test/tile-matrix-sets-reference.py

OGC's JSON sets are read by morecantile, the Géoplateforme's WMTS capabilities by OWSLib, the CRSs' units and the order
of their axes by PROJ (pyproj). For each set and matrix: `resolution` (CRS units a pixel, from its scale denominator),
`origin` (its top-left corner, easting or longitude first), its sizes; a WMTS layer's limits (`[minCol, minRow, maxCol,
maxRow]`) and its bounds in degrees.
"""

import json
import pathlib

import morecantile
import owslib
from morecantile.utils import meters_per_unit
from owslib.wmts import WebMapTileService
from pyproj import CRS

FIXTURES = pathlib.Path(__file__).resolve().parents[2] / "tests" / "fixtures"
#: OGC's rendering pixel (metres), which the scale denominators are given for
PIXEL = 0.28e-3
LAYERS = {
    "GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93": "2154_10cm_6_20",
    "ORTHOIMAGERY.ORTHOPHOTOS.LOW_RES.CRS84": "WGS84G_PO_0_12",
}


def ogc_set(path: pathlib.Path) -> dict:
    tms = morecantile.TileMatrixSet.model_validate_json(path.read_text())
    unit = meters_per_unit(CRS.from_user_input(tms.crs.to_wkt()))
    matrices = {}
    for z, matrix in enumerate(tms.tileMatrices):
        corner = tms.xy_bounds(0, 0, z)
        matrices[matrix.id] = {
            "resolution": matrix.scaleDenominator * PIXEL / unit,
            "origin": [corner.left, corner.top],
            "tileWidth": matrix.tileWidth,
            "tileHeight": matrix.tileHeight,
            "matrixWidth": matrix.matrixWidth,
            "matrixHeight": matrix.matrixHeight,
        }
    return {"matrices": matrices}


def wmts_set(service: WebMapTileService, layer: str, name: str) -> dict:
    tms = service.tilematrixsets[name]
    crs = CRS.from_user_input(tms.crs)
    north_first = crs.axis_info[0].direction == "north"
    limits = service[layer].tilematrixsetlinks[name].tilematrixlimits
    matrices = {}
    for matrix_id, limit in limits.items():
        matrix = tms.tilematrix[matrix_id]
        corner = list(matrix.topleftcorner)
        matrices[matrix_id] = {
            "resolution": matrix.scaledenominator * PIXEL / meters_per_unit(crs),
            "origin": corner[::-1] if north_first else corner,
            "tileWidth": matrix.tilewidth,
            "tileHeight": matrix.tileheight,
            "matrixWidth": matrix.matrixwidth,
            "matrixHeight": matrix.matrixheight,
            "limits": [limit.mintilecol, limit.mintilerow, limit.maxtilecol, limit.maxtilerow],
        }
    return {"matrices": matrices, "bounds": list(service[layer].boundingBoxWGS84)}


capabilities = (FIXTURES / "services" / "wmts-capabilities.xml").read_bytes()
service = WebMapTileService(None, xml=capabilities)
sets = {
    **{name: ogc_set(FIXTURES / "tile-matrix-sets" / f"{name}.json")
       for name in ("WebMercatorQuad", "WorldCRS84Quad", "EuropeanETRS89_LAEAQuad")},
    **{name: wmts_set(service, layer, name) for layer, name in LAYERS.items()},
}
made = f"scripts/test/tile-matrix-sets-reference.py: morecantile {morecantile.__version__}, OWSLib {owslib.__version__}"
(FIXTURES / "tile-matrix-sets" / "reference.json").write_text(json.dumps({"$comment": made, "sets": sets}, indent=2) + "\n")
print({name: len(each["matrices"]) for name, each in sets.items()})
