"""The Python package's reference (docs/python/reference.md), made from its signatures and docstrings: what the
package itself defines. The rest of isard's API is reached through the generic calls (docs/python/api.md).

    uv run python scripts/reference.py           (in packages/python; --check: fail if the page is not current)
"""

from __future__ import annotations

import inspect
import pathlib
import re
import sys

import isard_map
from isard_map import JsObject, Map
from isard_map._map_api import MapApi

#: How a method of isard's map other than the package's own is called
ANY = "m.<any_method>(*args, then=None, **options)"
PAGE = pathlib.Path(__file__).resolve().parents[3] / "docs" / "python" / "reference.md"


def signature(name: str, member: object) -> str:
    """`name(arguments)`, the annotations left out (the docstring says what they are)"""
    try:
        parameters = inspect.signature(member).parameters.values()
    except (TypeError, ValueError):
        return name
    shown = [str(p.replace(annotation=inspect.Parameter.empty)) for p in parameters if p.name not in ("self", "cls")]
    return f"{name}({', '.join(shown)})"


def entry(name: str, member: object, level: str = "###") -> str:
    doc = inspect.getdoc(member.fget if isinstance(member, property) else member) or ""
    shown = f"m.{name}" if isinstance(member, property) else signature(name, member)
    return f"{level} `{shown}`\n\n{doc}\n"


def traits() -> str:
    """The map's traits, with their `#:` comments"""
    source = inspect.getsource(Map)
    rows = re.findall(r"#: (.+)\n\s+(\w+) = traitlets\.", source)
    lines = ["| Trait | |", "|---|---|", *(f"| `{name}` | {doc} |" for doc, name in rows)]
    return "\n".join(lines) + "\n"


def page() -> str:
    # The package's own: `Map`'s, then those it inherits from the generated `MapApi` (`_map_api.py`)
    own = [
        (name, member)
        for cls in (Map, MapApi)
        for name, member in vars(cls).items()
        if not name.startswith("_") and (inspect.isfunction(member) or isinstance(member, property))
    ]
    parts = [
        "# Reference",
        "",
        "<!-- Made by packages/python/scripts/reference.py from the package's docstrings: not to edit -->",
        "",
        f"The `isard-map` package ({isard_map.__version__}): what it defines itself. Every other method of isard's map"
        " and of the objects it gives is called as [the whole API](./api) says, by its name in snake_case.",
        "",
        entry("Map", Map.__init__, "##").replace("`__init__(", "`Map(").replace("`Map", "`Map", 1),
        traits(),
        *(entry(name, member) if isinstance(member, property) else entry(name, member) for name, member in own),
        entry("<any_method>", Map.__getattr__).replace(
            "`<any_method>(name)`", "`m.<any_method>(*args, then=None, **options)`"
        ),
        "## Functions\n",
        *(
            entry(name, getattr(isard_map, name))
            for name in ("prop", "js", "ref", "geoplateforme_wfs", "ogc_features", "to_geojson")
        ),
        "## Handles\n",
        inspect.getdoc(JsObject) + "\n",
        *(entry(name, getattr(JsObject, name)) for name in ("get", "set", "value")),
    ]
    return "\n".join(parts).rstrip() + "\n"


if __name__ == "__main__":
    text = page()
    if "--check" in sys.argv:
        if not PAGE.exists() or PAGE.read_text() != text:
            print("docs/python/reference.md is not current: run scripts/reference.py in packages/python")
            sys.exit(1)
    else:
        PAGE.write_text(text)
