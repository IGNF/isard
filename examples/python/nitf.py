"""NITF images (#267, NITF 2.1, STANAG 4545): a CADRG-like frame of PLAN IGN (vector quantization: its RPF sections,
12-bit codes into 4 x 4 kernels into 216 colors) placed by its corners as a raster layer, read and decoded in the page
(`add_nitf`); IGN's ortho in JPEG blocks in another file: m.js.add_nitf(url=JPEG)."""

from isard_map import Map

CADRG = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v11/nitf/briancon-plan.ntf"
JPEG = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v11/nitf/briancon-ortho.ntf"

m = Map(center=(6.643, 44.9), zoom=13.4, projection="mercator")
m.js.add_nitf(url=CADRG, attribution="© IGN")
m
