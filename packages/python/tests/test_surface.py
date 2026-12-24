"""The package's public surface, frozen in `tests/fixtures/public-surface-python.json`: what `isard_map` exports,
each function's signature, `Map`'s constructor and methods (its own and those generated in `_map_api.py`), properties and traits. A
difference is an API change: when it is meant, `ISARD_RECORD=1 uv run pytest tests/test_surface.py` records it, and
the CHANGELOG says it. The TypeScript package's surface is frozen the same way (`scripts/test/public-surface.ts`).
"""

import inspect
import json
import os
import pathlib

import traitlets

import isard_map
from isard_map import Map

FIXTURE = pathlib.Path(__file__).resolve().parents[3] / "tests" / "fixtures" / "public-surface-python.json"
ABOUT = (
    "The public surface of the isard-map Python package (names and signatures; no documentation), written by "
    "packages/python/tests/test_surface.py with ISARD_RECORD=1: never edited by hand."
)


def described(member: object) -> str:
    if isinstance(member, property):
        return "property"
    if isinstance(member, traitlets.TraitType):
        return f"trait {type(member).__name__}"
    if inspect.isclass(member):
        return "class"
    if callable(member):
        return str(inspect.signature(member))
    return type(member).__name__


def members(cls: type) -> dict[str, str]:
    """The public members the package declares for `cls`: its own and its generated base's, not anywidget's, and its
    constructor's keywords when it declares one"""
    declared = [base for base in cls.__mro__ if base.__module__.startswith("isard_map")]
    public = {name for base in declared for name in vars(base) if not name.startswith("_")}
    constructor = {"__init__"} & {name for base in declared for name in vars(base)}
    names = sorted(public | constructor)
    return {name: described(inspect.getattr_static(cls, name)) for name in names}


def surface() -> dict[str, object]:
    exported = {name: described(getattr(isard_map, name)) for name in sorted(isard_map.__all__)}
    classes = {name: members(getattr(isard_map, name)) for name, kind in exported.items() if kind == "class"}
    return {"about": ABOUT, "exports": exported, "classes": classes}


def test_the_package_exports_what_the_fixture_records():
    current = surface()
    if os.environ.get("ISARD_RECORD"):
        FIXTURE.write_text(json.dumps(current, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    recorded = json.loads(FIXTURE.read_text(encoding="utf-8"))

    assert current["exports"] == recorded["exports"]
    for name, cls in current["classes"].items():
        assert cls == recorded["classes"].get(name), f"{name}'s members changed"
    assert Map.__name__ in recorded["classes"]
