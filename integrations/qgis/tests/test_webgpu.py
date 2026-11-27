"""WebGPU in the panel's web view, without QGIS: the Chromium flag, the viewer's error."""

import unittest

from isard_viewer.webgpu import chromium_flags, webgpu_missing


class ChromiumFlags(unittest.TestCase):
    def test_added_once_to_the_flags_set(self):
        self.assertEqual(chromium_flags(None), '--enable-unsafe-webgpu')
        self.assertEqual(chromium_flags(''), '--enable-unsafe-webgpu')
        self.assertEqual(chromium_flags('--disable-gpu-vsync '), '--disable-gpu-vsync --enable-unsafe-webgpu')
        self.assertEqual(chromium_flags('--enable-unsafe-webgpu --foo'), '--enable-unsafe-webgpu --foo')


class WebGpuMissing(unittest.TestCase):
    def test_the_map_not_made_for_want_of_webgpu(self):
        self.assertTrue(webgpu_missing('isard: WebGPU is not available: this browser gave no GPU adapter'))
        self.assertFalse(webgpu_missing('unreadable bridge event: SyntaxError'))
        self.assertFalse(webgpu_missing(None))


if __name__ == '__main__':
    unittest.main()
