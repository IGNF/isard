"""WebGPU in the panel's web view, without QGIS: the Chromium flag that asks Qt WebEngine for it, and the viewer's
error when it gives none."""

WEBGPU_FLAG = '--enable-unsafe-webgpu'


def chromium_flags(flags):
    """``QTWEBENGINE_CHROMIUM_FLAGS`` with WebGPU asked for: Qt WebEngine's Chromium leaves it off. The flags already
    set are kept; Qt WebEngine reads them once, when its first web view starts."""
    parts = (flags or '').split()
    return ' '.join(parts if WEBGPU_FLAG in parts else [*parts, WEBGPU_FLAG])


def webgpu_missing(message):
    """Whether a viewer's error says its map was not made for want of WebGPU (``GeoMap.create``'s rejection)"""
    return 'WebGPU is not available' in (message or '')
