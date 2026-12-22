"""Pure derived-asset framebuffer contracts: NO compositor or wallpaper processes.

Checks the parts of ``tests/e2e/sway/g06_derived_render.py`` that judge a
captured framebuffer, using frames built from the band model instead of a real
compositor. The real Sway journey in CI remains the only rendering evidence.
"""
from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "e2e" / "sway"))
import g06_derived_render as g06  # noqa: E402
from test_g06_pool_derivation_cli import decode_png  # noqa: E402

GRAY = (63, 63, 63)  # an unrelated compositor background colour


def ppm(width, height, payload: bytes) -> bytes:
    assert len(payload) == width * height * 3
    return f"P6\n{width} {height}\n255\n".encode() + payload


def sources() -> list[tuple[dict, g06.Bands]]:
    return [(spec, g06.Bands(Path("unused"), spec["source_size"], spec["axis"], spec["stops"]))
            for spec in g06.OUTPUTS]


def model_frame(source: g06.Bands, width: int, height: int, *, offsets=None,
                stretch: bool = False, recolor: dict | None = None) -> bytes:
    """A frame showing the centred crop, or a deliberately wrong variant of it."""
    recolor = recolor or {}
    ratio, offset_x, offset_y = g06.cover_model(source, width, height)
    if offsets is not None:
        offset_x, offset_y = offsets

    def tone(color):
        return bytes(recolor.get(color, color))

    if source.axis == "x":
        row = bytearray()
        for x in range(width):
            if stretch:
                row += tone(source.color_at(int(x * source.width / width), 0))
            else:
                row += tone(source.color_at(int((x + offset_x) / ratio), 0))
        return ppm(width, height, bytes(row) * height)
    rows = []
    for y in range(height):
        position = int(y * source.height / height) if stretch else int((y + offset_y) / ratio)
        rows.append(tone(source.color_at(0, position)) * width)
    return ppm(width, height, b"".join(rows))


def plain(width: int, height: int, color=GRAY) -> bytes:
    return ppm(width, height, bytes(color) * width * height)


class DerivedFramebufferContracts(unittest.TestCase):
    def test_cover_model_and_every_edge_separates_crop_from_stretch(self):
        landscape, portrait = sources()
        self.assertEqual(g06.cover_model(landscape[1], 3840, 2160), (1.0, 128, 0))
        self.assertEqual(g06.cover_model(portrait[1], 1080, 1920), (0.75, 0, 240))
        cropped = [g06.derived_position(landscape[1], edge, 3840, 2160) for edge in landscape[1].boundaries]
        self.assertEqual(cropped, [512.0, 1408.0, 3072.0])
        stretched = [g06.stretched_position(landscape[1], edge, 3840, 2160) for edge in landscape[1].boundaries]
        self.assertEqual(stretched, [600.0, 1440.0, 3000.0])
        self.assertEqual(
            [g06.derived_position(portrait[1], edge, 1080, 1920) for edge in portrait[1].boundaries],
            [528.0, 1296.0],
        )
        self.assertEqual(
            [round(g06.stretched_position(portrait[1], edge, 1080, 1920), 1) for edge in portrait[1].boundaries],
            [614.4, 1228.8],
        )
        g06.assert_fixtures_discriminate()
        # An edge in the exact middle of a source keeps its position whether the
        # source is cropped or stretched, so such a fixture must be refused.
        centred = ({"name": "centred", "mode": (3840, 2160), "axis": "x", "source_size": (4096, 2160),
                    "stops": ((0, g06.RED), (2048, g06.BLUE))},)
        with self.assertRaisesRegex(g06.E2EFailure, "cannot tell a crop"):
            g06.assert_fixtures_discriminate(centred)

    def test_centred_crop_frames_pass_for_both_outputs(self):
        for spec, source in sources():
            width, height = spec["mode"]
            with self.subTest(output=spec["name"]):
                report = g06.frame_report(model_frame(source, width, height), source, width, height)
                self.assertEqual(report["interior_coverage"], 1.0)
                self.assertGreaterEqual(report["samples"], 1000)
                self.assertEqual(
                    [report["edges"][str(edge)] for edge in source.boundaries],
                    [int(g06.derived_position(source, edge, width, height)) for edge in source.boundaries],
                )
                g06.judge(report, source, width, height)

    def test_the_source_stretched_onto_the_output_is_rejected(self):
        # swaybg's default mode is stretch: applying the un-derived source
        # would draw this frame, and it must not pass as the derived asset.
        for spec, source in sources():
            width, height = spec["mode"]
            with self.subTest(output=spec["name"]), self.assertRaisesRegex(g06.E2EFailure, "band edge"):
                g06.judge(g06.frame_report(model_frame(source, width, height, stretch=True),
                                           source, width, height), source, width, height)

    def test_a_top_or_left_aligned_crop_is_rejected(self):
        for spec, source in sources():
            width, height = spec["mode"]
            with self.subTest(output=spec["name"]), self.assertRaisesRegex(g06.E2EFailure, "band edge"):
                g06.judge(g06.frame_report(model_frame(source, width, height, offsets=(0, 0)),
                                           source, width, height), source, width, height)

    def test_a_wrong_band_colour_or_a_mostly_empty_frame_is_rejected(self):
        for spec, source in sources():
            width, height = spec["mode"]
            middle = source.stops[1][1]
            with self.subTest(output=spec["name"], frame="one band recoloured"):
                report = g06.frame_report(model_frame(source, width, height, recolor={middle: GRAY}),
                                          source, width, height)
                self.assertLess(report["interior_coverage"], g06.MIN_INTERIOR_COVERAGE)
                with self.assertRaisesRegex(g06.E2EFailure, "interior coverage"):
                    g06.judge(report, source, width, height)
            # Only the first band is right; the rest is the bare background.
            first = source.stops[0][1]
            blank = {color: GRAY for _, color in source.stops[1:]}
            with self.subTest(output=spec["name"], frame="first band only"):
                report = g06.frame_report(model_frame(source, width, height, recolor=blank),
                                          source, width, height)
                self.assertLess(report["interior_coverage"], g06.MIN_INTERIOR_COVERAGE)
                self.assertNotEqual(report["edges"][str(source.boundaries[0])], None)
                with self.assertRaisesRegex(g06.E2EFailure, "interior coverage"):
                    g06.judge(report, source, width, height)

    def test_a_bare_background_frame_is_rejected(self):
        for spec, source in sources():
            width, height = spec["mode"]
            with self.subTest(output=spec["name"]):
                report = g06.frame_report(plain(width, height), source, width, height)
                self.assertEqual(report["interior_coverage"], 0.0)
                self.assertIsNone(report["edges"][str(source.boundaries[0])])
                with self.assertRaisesRegex(g06.E2EFailure, "interior coverage"):
                    g06.judge(report, source, width, height)
                self.assertEqual(g06.uniform_coverage(plain(width, height), GRAY), 1.0)
                self.assertEqual(g06.center_color(plain(width, height)), GRAY)
                self.assertEqual(g06.uniform_coverage(model_frame(source, width, height), GRAY), 0.0)

    def test_wrong_or_truncated_framebuffer_sizes_are_fatal(self):
        landscape, _ = sources()
        source = landscape[1]
        frame = model_frame(source, 3840, 2160)
        with self.assertRaisesRegex(g06.E2EFailure, "wrong framebuffer dimensions"):
            g06.frame_report(frame, source, 2160, 3840)
        with self.assertRaises(g06.E2EFailure):
            g06.frame_report(frame[:-1], source, 3840, 2160)
        with self.assertRaises(g06.E2EFailure):
            g06.frame_report(b"not a ppm", source, 3840, 2160)

    def test_the_virtual_output_mode_is_read_back_not_assumed(self):
        good = [{"name": "HEADLESS-1", "active": True, "current_mode": {"width": 3840, "height": 2160}}]
        g06.check_output_mode(good, (3840, 2160))
        for wrong in (
            good + good,
            [{**good[0], "name": "DP-1"}],
            [{**good[0], "active": False}],
            [{**good[0], "current_mode": {"width": 1280, "height": 720}}],
            [{**good[0], "current_mode": {"width": 2160, "height": 3840}}],
            [{k: v for k, v in good[0].items() if k != "current_mode"}],
            [],
        ):
            with self.subTest(wrong=wrong), self.assertRaises(g06.E2EFailure):
                g06.check_output_mode(wrong, (3840, 2160))

    def test_fixture_files_match_their_analytic_model(self):
        with tempfile.TemporaryDirectory() as temp:
            for name, size, axis, stops in (
                ("stripes.png", (70, 30), "x", ((0, g06.RED), (20, g06.GREEN), (50, g06.WHITE))),
                ("bands.png", (24, 60), "y", ((0, g06.PURPLE), (17, g06.TEAL), (41, g06.CYAN))),
            ):
                source = g06.Bands(Path(temp) / name, size, axis, stops)
                source.write()
                image = decode_png(source.path.read_bytes())
                self.assertEqual((image.width, image.height, image.channels), (*size, 3))
                for y in range(0, size[1], 3):
                    for x in range(0, size[0], 4):
                        self.assertEqual(image.color(x, y), source.color_at(x, y), f"{name} ({x}, {y})")
                self.assertEqual(source.content_id.count("sha256:"), 1)
        with self.assertRaises(ValueError):
            g06.Bands(Path("unused"), (10, 10), "z", ((0, g06.RED),))
        with self.assertRaises(ValueError):
            g06.Bands(Path("unused"), (10, 10), "x", ((1, g06.RED),))
        with self.assertRaises(ValueError):
            g06.Bands(Path("unused"), (10, 10), "x", ((0, g06.RED), (5, g06.BLUE), (5, g06.GREEN)))
        with self.assertRaises(ValueError):
            g06.Bands(Path("unused"), (10, 10), "x", ((0, g06.RED), (10, g06.BLUE)))


if __name__ == "__main__":
    unittest.main()
