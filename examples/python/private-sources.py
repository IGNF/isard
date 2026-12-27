"""Private sources: a private stream of the Géoplateforme read with an account, its login and password taken from the
environment (`GEOPF_LOGIN`, `GEOPF_PASSWORD`). Signed in, its `Authorization` header goes with every request isard
makes in the page to the private streams (`setRequestHeaders`, called in the page), and the communes of the Métropole
Nice Côte d'Azur come as vector tiles, colored by their forest; `sign_out()` stops the header."""

import base64
import os

from isard_map import Map

PRIVATE = "https://data.geopf.fr/private/"
COMMUNES = f"{PRIVATE}tms/1.0.0/beta-ign-poc-mnca-gpcommunes_23-04-2026_tms"
LAYER = "indic_agreggpcommune_temp1_d006"
STYLE = {
    "version": 8,
    "sources": {
        "communes": {"type": "vector", "tiles": [f"{COMMUNES}/{{z}}/{{x}}/{{y}}.pbf"], "minzoom": 8, "maxzoom": 18}
    },
    "layers": [
        {
            "id": "forest",
            "type": "fill",
            "source": "communes",
            "source-layer": LAYER,
            "paint": {
                # Hectares of forest in a commune, its least and its most
                "fill-color": [
                    "interpolate",
                    ["linear"],
                    ["coalesce", ["get", "total_forest"], 0],
                    1700,
                    "#c7e9c0",
                    21700,
                    "#006d2c",
                ],
                "fill-opacity": 0.75,
            },
        },
        {
            "id": "outline",
            "type": "line",
            "source": "communes",
            "source-layer": LAYER,
            "paint": {"line-color": "#ffffff", "line-width": 1},
        },
    ],
}

m = Map(center=(7.18, 43.9), zoom=9.5, basemap="ign-plan-grey")
isard = m.module("isard")


def sign_in(login, password):
    """The account's header (Basic, its login and password in base64) on the private streams, then the communes"""
    token = base64.b64encode(f"{login}:{password}".encode()).decode()
    isard.set_request_headers(PRIVATE, {"Authorization": f"Basic {token}"})
    return m.vector_tiles(style=STYLE, attribution="Métropole Nice Côte d’Azur, IGN (beta)").vectors()


def sign_out():
    """No header on the private streams any more"""
    isard.set_request_headers(PRIVATE)


if os.environ.get("GEOPF_LOGIN") and os.environ.get("GEOPF_PASSWORD"):
    communes = sign_in(os.environ["GEOPF_LOGIN"], os.environ["GEOPF_PASSWORD"])
m
