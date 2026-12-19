"""Offline G-06 journey: local pools -> per-output selection -> derived pixels.

Runs the *real* ezwallpaper executable built by CI (``cargo build --bin
ezwallpaper``) on synthetic 4K and portrait PNG pools. The journey uses only
``rotate next --dry-run`` (planning) and ``derive`` (headless Core). It never
applies a wallpaper, contacts a compositor or desktop command, creates rotation
state, or touches the network. PATH contains no executable, so no desktop
command can run by accident.

Derived pixels are read back by the small PNG decoder in this file, written
from the PNG scanline specification and independent of the image-rs decoder the
CLI uses. This is derived-*file* evidence. It is NOT compositor, niri/Noctalia,
GPU or physical-display evidence, and it says nothing about live providers.
"""
from __future__ import annotations

from collections.abc import Sequence
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from png_integrity import PngIntegrityError, inspect_png_integrity  # noqa: E402

# The Ubuntu CI job builds this binary before invoking the journey.
BINARY = Path(os.environ.get("EZ_WALLPAPER_TEST_BINARY", "target/debug/ezwallpaper")).resolve()

Color = tuple[int, int, int]
_NON_ZERO = re.compile(rb"[\x01-\xff]")
_CHANNEL_TOLERANCE = 2
_EDGE_TOLERANCE = 24

RED: Color = (200, 40, 40)
BLUE: Color = (40, 40, 200)
GREEN: Color = (40, 200, 40)
WHITE: Color = (230, 230, 230)
AMBER: Color = (240, 200, 20)
CYAN: Color = (20, 200, 240)
PURPLE: Color = (120, 30, 160)
TEAL: Color = (30, 160, 120)


def _chunk(kind: bytes, body: bytes) -> bytes:
    return (struct.pack(">I", len(body)) + kind + body
            + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF))


def _png_bytes(width: int, height: int, color_type: int, scanlines: list[bytes]) -> bytes:
    """Assemble a PNG from complete scanlines (one filter byte plus pixel data)."""
    header = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", header)
            + _chunk(b"IDAT", zlib.compress(b"".join(scanlines), 6)) + _chunk(b"IEND", b""))


class Source:
    """A synthetic RGB image: one background colour plus solid rectangles.

    ``rects`` are ``(x0, y0, x1, y1, colour)`` half-open boxes; later boxes win.
    ``color_at`` is an analytic model of the pixels, so derived output can be
    checked without decoding the source with the CLI's decoder.
    """

    def __init__(self, path: Path, width: int, height: int, background: Color, rects=()) -> None:
        self.path = path
        self.width = width
        self.height = height
        self.background = background
        self.rects = tuple(rects)
        self.sha256 = ""
        self.content_id = ""

    def color_at(self, x: int, y: int) -> Color:
        color = self.background
        for x0, y0, x1, y1, rect_color in self.rects:
            if x0 <= x < x1 and y0 <= y < y1:
                color = rect_color
        return color

    def write(self) -> None:
        cache: dict[tuple, bytes] = {}
        scanlines = []
        for y in range(self.height):
            active = tuple(rect for rect in self.rects if rect[1] <= y < rect[3])
            row = cache.get(active)
            if row is None:
                pixels = bytearray(bytes(self.background) * self.width)
                for x0, _y0, x1, _y1, color in active:
                    pixels[x0 * 3:x1 * 3] = bytes(color) * (x1 - x0)
                row = bytes(pixels)
                cache[active] = row
            scanlines.append(b"\x00" + row)
        self.path.write_bytes(_png_bytes(self.width, self.height, 2, scanlines))
        digest = hashlib.sha256(self.path.read_bytes()).hexdigest()
        self.sha256 = digest
        self.content_id = f"sha256:{digest}"


def _paeth(a: int, b: int, c: int) -> int:
    distance = a + b - c
    da, db, dc = abs(distance - a), abs(distance - b), abs(distance - c)
    if da <= db and da <= dc:
        return a
    return b if db <= dc else c


def _reconstruct(filter_type: int, line: bytes, previous: bytes, bpp: int) -> bytes:
    """Reverse one PNG scanline filter exactly as the PNG specification defines it."""
    stride = len(line)
    if filter_type == 0:  # None
        return line
    if filter_type == 2:  # Up: only bytes that differ from the row above change it.
        out = bytearray(previous)
        for match in _NON_ZERO.finditer(line):
            index = match.start()
            out[index] = (line[index] + previous[index]) & 0xFF
        return bytes(out)
    out = bytearray(line)
    for index in range(stride):
        left = out[index - bpp] if index >= bpp else 0
        above = previous[index]
        corner = previous[index - bpp] if index >= bpp else 0
        if filter_type == 1:  # Sub
            prediction = left
        elif filter_type == 3:  # Average
            prediction = (left + above) >> 1
        elif filter_type == 4:  # Paeth
            prediction = _paeth(left, above, corner)
        else:
            raise ValueError(f"unsupported PNG scanline filter {filter_type}")
        out[index] = (out[index] + prediction) & 0xFF
    return bytes(out)


class DecodedPng:
    """Raw 8-bit RGB/RGBA rows of a decoded PNG."""

    def __init__(self, width: int, height: int, channels: int, rows: list[bytes]) -> None:
        self.width = width
        self.height = height
        self.channels = channels
        self.rows = rows

    def pixel(self, x: int, y: int) -> tuple[int, ...]:
        start = x * self.channels
        return tuple(self.rows[y][start:start + self.channels])

    def color(self, x: int, y: int) -> Color:
        red, green, blue = self.pixel(x, y)[:3]
        return (red, green, blue)

    def alpha(self, x: int, y: int) -> int:
        return self.pixel(x, y)[3] if self.channels == 4 else 255


def decode_png(blob: bytes) -> DecodedPng:
    """Decode an 8-bit non-interlaced RGB/RGBA PNG with the scanline spec."""
    width, height = inspect_png_integrity(blob)
    channels = 0
    idat: list[bytes] = []
    position = 8
    while position < len(blob):
        length, kind = struct.unpack_from(">I4s", blob, position)
        body = blob[position + 8:position + 8 + length]
        if kind == b"IHDR":
            channels = 3 if body[9] == 2 else 4
        elif kind == b"IDAT":
            idat.append(body)
        position += 12 + length
    stride = width * channels
    raw = zlib.decompress(b"".join(idat))
    if len(raw) != (stride + 1) * height:
        raise ValueError("inflated scanlines do not match the PNG geometry")
    rows: list[bytes] = []
    previous = bytes(stride)
    offset = 0
    for _ in range(height):
        row = _reconstruct(raw[offset], raw[offset + 1:offset + 1 + stride], previous, channels)
        rows.append(row)
        previous = row
        offset += 1 + stride
    return DecodedPng(width, height, channels, rows)


def _filter_scanline(filter_type: int, raw: bytes, previous: bytes, bpp: int) -> bytes:
    """Apply one PNG scanline filter; the forward direction of ``_reconstruct``."""
    out = bytearray(len(raw))
    for index in range(len(raw)):
        left = raw[index - bpp] if index >= bpp else 0
        above = previous[index]
        corner = previous[index - bpp] if index >= bpp else 0
        if filter_type == 1:
            prediction = left
        elif filter_type == 2:
            prediction = above
        elif filter_type == 3:
            prediction = (left + above) >> 1
        elif filter_type == 4:
            prediction = _paeth(left, above, corner)
        else:
            prediction = 0
        out[index] = (raw[index] - prediction) & 0xFF
    return bytes([filter_type]) + bytes(out)


def _noisy_rows(width: int, height: int, channels: int) -> list[bytes]:
    """Deterministic pseudo-random pixels, so every filter has real work to do."""
    state = 0x5EED1234
    rows = []
    for _ in range(height * width * channels):
        state = (state * 1103515245 + 12345) & 0x7FFFFFFF
        rows.append((state >> 7) & 0xFF)
    stride = width * channels
    return [bytes(rows[y * stride:(y + 1) * stride]) for y in range(height)]


def _channel_distance(first: Sequence, second: Sequence) -> int:
    return max(abs(a - b) for a, b in zip(first, second))


def _first_departure(image: DecodedPng, fixed: int, start: int, end: int, step: int,
                     color: Color, *, vertical: bool) -> int:
    """First coordinate along a line whose colour is clearly not ``color``."""
    position = start
    while (end - position) * step > 0:
        x, y = (fixed, position) if vertical else (position, fixed)
        if _channel_distance(image.color(x, y), color) > _EDGE_TOLERANCE:
            return position
        position += step
    raise AssertionError(f"no colour change along the sampled line near {start}")


class IndependentPngDecoderTests(unittest.TestCase):
    """The readback used by the journey must itself be correct."""

    def test_round_trips_every_scanline_filter_and_channel_count(self) -> None:
        for channels in (3, 4):
            rows = _noisy_rows(7, 5, channels)
            for filter_type in range(5):
                with self.subTest(channels=channels, filter_type=filter_type):
                    scanlines = []
                    previous = bytes(7 * channels)
                    for raw in rows:
                        scanlines.append(_filter_scanline(filter_type, raw, previous, channels))
                        previous = raw
                    decoded = decode_png(_png_bytes(7, 5, 2 if channels == 3 else 6, scanlines))
                    self.assertEqual((decoded.width, decoded.height, decoded.channels), (7, 5, channels))
                    self.assertEqual(decoded.rows, rows)

    def test_refuses_bytes_that_are_not_a_supported_png(self) -> None:
        unsupported = (PngIntegrityError, ValueError, zlib.error, struct.error)
        with self.assertRaises(unsupported):
            decode_png(b"not a png")
        rows = [bytes(range(12)) for _ in range(3)]
        truncated = _png_bytes(4, 3, 2, [b"\x00" + row for row in rows])
        with self.assertRaises(unsupported):
            decode_png(truncated[:-20])


class G06OfflinePoolDerivationTests(unittest.TestCase):
    """Real CLI: local pools -> per-output selection -> per-output derived pixels."""

    def setUp(self) -> None:
        if not BINARY.is_file():
            self.fail(f"build the CLI before running the G-06 journey: {BINARY}")
        self.temporary = tempfile.TemporaryDirectory(prefix="ezwallpaper-g06-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.empty_path = self.root / "no-executables-on-path"
        self.empty_path.mkdir()
        self.state = self.root / "state" / "rotation.json"
        self.state.parent.mkdir()
        pools = {"landscape": self.root / "landscape", "portrait": self.root / "portrait"}
        for pool in pools.values():
            pool.mkdir()
        self.derived = self.root / "derived"
        self.derived.mkdir()
        landscape, portrait = pools["landscape"], pools["portrait"]
        self.landscape = [
            Source(landscape / "a-3840x2160.png", 3840, 2160, RED, [(1920, 0, 3840, 2160, BLUE)]),
            Source(landscape / "c-4096x2160.png", 4096, 2160, RED, [
                (1024, 0, 4096, 2160, GREEN), (2048, 0, 4096, 2160, BLUE),
                (3072, 0, 4096, 2160, WHITE)]),
        ]
        self.portrait = [
            Source(portrait / "p-1080x1920.png", 1080, 1920, AMBER, [(0, 960, 1080, 1920, CYAN)]),
            Source(portrait / "q-1440x2560.png", 1440, 2560, PURPLE, [(0, 1280, 1440, 2560, TEAL)]),
        ]
        self.undersized = [
            Source(landscape / "small-1920x1080.png", 1920, 1080, RED),
            Source(portrait / "small-720x1280.png", 720, 1280, AMBER),
        ]
        self.corrupt = [landscape / "corrupt.png", portrait / "corrupt.png"]
        for source in self.landscape + self.portrait + self.undersized:
            source.write()
        for path in self.corrupt:
            path.write_bytes(b"this is not an image")
        self.original_hashes = {
            path: hashlib.sha256(path.read_bytes()).hexdigest()
            for pool in pools.values() for path in sorted(pool.iterdir())
        }
        self.profile = self.root / "rotation.json"
        # The Epic #60 desktop: a 4K landscape output and a portrait output.
        self.profile.write_text(json.dumps({
            "schema_version": 1, "owner": "ezwallpaper", "outputs": [
                {"name": "DP-1", "dir": "landscape", "min_width": 3840, "min_height": 2160},
                {"name": "HDMI-A-1", "dir": "portrait", "min_width": 1080, "min_height": 1920},
            ]}), encoding="utf-8")

    def cli(self, *args: str, timeout: int = 240) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        for name in ("DISPLAY", "WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"):
            env.pop(name, None)
        env.update({"PATH": str(self.empty_path), "XDG_STATE_HOME": str(self.root / "xdg-state")})
        return subprocess.run([str(BINARY), *args], cwd=self.root, env=env,
                              capture_output=True, text=True, timeout=timeout, check=False)

    def assert_pools_untouched(self) -> None:
        current = {
            path: hashlib.sha256(path.read_bytes()).hexdigest()
            for name in ("landscape", "portrait")
            for path in sorted((self.root / name).iterdir())
        }
        self.assertEqual(current, self.original_hashes)
        self.assertFalse(self.state.exists(), "a dry-run must not create rotation state")
        self.assertFalse(self.state.with_name(self.state.name + ".lock").exists())
        self.assertFalse((self.root / "xdg-state").exists(), "no XDG state directory is needed")

    def assert_cover_pixels(self, image: DecodedPng, source: Source, width: int, height: int) -> None:
        """Cover fit: centred crop, uniform scale, interior colours from the source model."""
        self.assertEqual((image.width, image.height, image.channels), (width, height, 3))
        scale = max(width / source.width, height / source.height)
        offset_x = (source.width - width / scale) / 2
        offset_y = (source.height - height / scale) / 2
        guard = int(6 / scale) + 2
        checked = 0
        for y in range(17, height, max(1, height // 14)):
            for x in range(19, width, max(1, width // 16)):
                source_x = int(offset_x + x / scale)
                source_y = int(offset_y + y / scale)
                expected = source.color_at(source_x, source_y)
                # Skip samples close to a band edge, where resampling blends colours.
                near_edge = any(
                    source.color_at(
                        min(source.width - 1, max(0, source_x + dx)),
                        min(source.height - 1, max(0, source_y + dy))) != expected
                    for dx, dy in ((guard, 0), (-guard, 0), (0, guard), (0, -guard)))
                if near_edge:
                    continue
                actual = image.color(x, y)
                self.assertLessEqual(_channel_distance(actual, expected), _CHANNEL_TOLERANCE,
                                     f"pixel ({x}, {y}) is {actual}, expected {expected}")
                checked += 1
        self.assertGreaterEqual(checked, 100, "too few interior samples were checked")

    def derive(self, source: Source, name: str, width: int, height: int, fit: str = "cover") -> tuple:
        destination = self.derived / name
        started = time.monotonic()
        result = self.cli("derive", str(source.path), str(destination), "--width", str(width),
                          "--height", str(height), "--fit", fit, "--format", "png", "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["schema_version"], 1)
        self.assertEqual((report["width"], report["height"]), (width, height))
        self.assertEqual(report["fit"], fit)
        self.assertEqual(report["format"], "png")
        self.assertEqual(report["source_content_id"], source.content_id)
        self.assertEqual(Path(report["path"]).resolve(), destination.resolve())
        blob = destination.read_bytes()
        self.assertEqual(report["content_id"], "sha256:" + hashlib.sha256(blob).hexdigest())
        return decode_png(blob), time.monotonic() - started

    def test_selection_honours_decoded_floors_without_touching_anything(self) -> None:
        command = ["rotate", "next", "--profile", str(self.profile), "--state", str(self.state),
                   "--epoch", "500000", "--dry-run", "--json"]
        first = self.cli(*command)
        self.assertEqual(first.returncode, 0, first.stderr)
        second = self.cli(*command)
        self.assertEqual(second.stdout, first.stdout, "a stateless preview must be deterministic")

        report = json.loads(first.stdout)
        self.assertEqual(report["schema_version"], 1)
        outcomes = {entry["output"]: entry for entry in report["outputs"]}
        self.assertEqual(set(outcomes), {"DP-1", "HDMI-A-1"})
        eligible = {"DP-1": self.landscape, "HDMI-A-1": self.portrait}
        for name, candidates in eligible.items():
            with self.subTest(output=name):
                outcome = outcomes[name]
                self.assertEqual(outcome["decision"], "select")
                self.assertEqual(outcome["epoch"], 500000)
                self.assertFalse(outcome["applied_path_observed"], "a preview applies nothing")
                self.assertFalse(outcome["visually_verified"], "path planning is not pixel proof")
                selected = Path(outcome["path"]).resolve()
                self.assertIn(selected, [source.path.resolve() for source in candidates])
                digest = hashlib.sha256(selected.read_bytes()).hexdigest()
                self.assertEqual(outcome["content_id"], "sha256:" + digest)
        ineligible = ([source.path.resolve() for source in self.undersized]
                      + [path.resolve() for path in self.corrupt])
        for name, outcome in outcomes.items():
            self.assertNotIn(Path(outcome["path"]).resolve(), ineligible,
                             f"{name} selected a file that fails its decoded pixel floor")
        skipped = [line for line in first.stderr.splitlines() if "skipping undecodable" in line]
        self.assertEqual(len(skipped), len(self.corrupt), first.stderr)
        for path in self.corrupt:
            self.assertIn(path.name, first.stderr)
        self.assert_pools_untouched()

    def test_decoded_floors_exclude_every_file_below_them(self) -> None:
        """Each axis of the floor is checked on decoded pixels, not on file names."""
        files = []
        # Floors are per-axis minima. For each output one file passes only the
        # width axis and another only the height axis, so both axes must be checked.
        pools = {
            "DP-1": ("subfloor-landscape", ((3840, 1080), (1920, 2160), (1080, 1280))),
            "HDMI-A-1": ("subfloor-portrait", ((1080, 1280), (720, 1920), (3840, 1080))),
        }
        for name, (directory, shapes) in pools.items():
            (self.root / directory).mkdir()
            for width, height in shapes:
                source = Source(self.root / directory / f"subfloor-{width}x{height}.png",
                                width, height, RED, [(width // 2, 0, width, height, BLUE)])
                source.write()
                files.append((name, source.path.resolve()))

        def preview(outputs: list[dict]) -> dict[str, dict]:
            profile = self.root / "subfloor-profile.json"
            profile.write_text(json.dumps(
                {"schema_version": 1, "owner": "ezwallpaper", "outputs": outputs}), encoding="utf-8")
            result = self.cli("rotate", "next", "--profile", str(profile), "--state", str(self.state),
                              "--epoch", "500000", "--dry-run", "--json")
            self.assertEqual(result.returncode, 0, result.stderr)
            return {entry["output"]: entry for entry in json.loads(result.stdout)["outputs"]}

        # Control: without floors every one of these files is a selectable candidate.
        unfloored = preview([{"name": name, "dir": directory} for name, (directory, _) in pools.items()])
        for name, outcome in unfloored.items():
            self.assertEqual(outcome["decision"], "select", name)
            self.assertIn((name, Path(outcome["path"]).resolve()), files, name)

        # With the per-output floors every file of each pool fails one axis, so
        # the pool is honestly empty instead of serving an undersized image.
        floors = {"DP-1": (3840, 2160), "HDMI-A-1": (1080, 1920)}
        floored = preview([{"name": name, "dir": directory, "min_width": floors[name][0],
                            "min_height": floors[name][1]}
                           for name, (directory, _) in pools.items()])
        self.assertEqual(set(floored), {"DP-1", "HDMI-A-1"})
        for name, outcome in floored.items():
            self.assertEqual(outcome["decision"], "empty_pool", name)
            self.assertIsNone(outcome["content_id"], name)
            self.assertIsNone(outcome["path"], name)
            self.assertFalse(outcome["applied_path_observed"], name)
        self.assert_pools_untouched()

    def test_eligible_candidates_derive_exact_per_output_pixels(self) -> None:
        for source in self.landscape:
            with self.subTest(source=source.path.name):
                image, _ = self.derive(source, source.path.stem + "-3840x2160.png", 3840, 2160)
                self.assert_cover_pixels(image, source, 3840, 2160)
                middle = image.height // 2
                if source.width == 3840:
                    edge = _first_departure(image, middle, 0, image.width, 1, RED, vertical=False)
                    self.assertLessEqual(abs(edge - 1920), 1, "left/right halves must not move")
                else:
                    # A 4096-wide source at 3840 wide: cover crops 128 px from each side
                    # instead of squeezing the stripes towards 960/1920/2880.
                    expected = [(RED, 896), (GREEN, 1920), (BLUE, 2944)]
                    position = 0
                    for colour, expected_edge in expected:
                        edge = _first_departure(image, middle, position, image.width, 1, colour,
                                                vertical=False)
                        self.assertLessEqual(abs(edge - expected_edge), 1)
                        position = edge
        for source in self.portrait:
            with self.subTest(source=source.path.name):
                image, _ = self.derive(source, source.path.stem + "-1080x1920.png", 1080, 1920)
                self.assert_cover_pixels(image, source, 1080, 1920)
                centre = image.width // 2
                top = source.color_at(0, 0)
                edge = _first_departure(image, centre, 0, image.height, 1, top, vertical=True)
                # Same-size sources keep the tone edge exactly; a 0.75 Lanczos3
                # downscale softens it by a few pixels but must not move it.
                self.assertLessEqual(abs(edge - 960), 1 if source.height == 1920 else 4)
        self.assert_pools_untouched()

    def test_contain_letterboxes_instead_of_stretching(self) -> None:
        wide = Source(self.root / "wide-1080x540.png", 1080, 540, RED, [(540, 0, 1080, 540, BLUE)])
        wide.write()
        image, _ = self.derive(wide, "letterboxed-1080x1920.png", 1080, 1920, fit="contain")
        self.assertEqual((image.width, image.height, image.channels), (1080, 1920, 4))
        for x in (12, 530, 550, 1068):
            for y in (100, 689, 1230, 1800):
                self.assertEqual(image.alpha(x, y), 0, f"({x}, {y}) must be transparent padding")
            for y in (690, 960, 1229):
                self.assertEqual(image.alpha(x, y), 255, f"({x}, {y}) must be the source image")
                expected = RED if x < 540 else BLUE
                self.assertLessEqual(_channel_distance(image.color(x, y), expected), _CHANNEL_TOLERANCE)
        edge = _first_departure(image, 960, 0, image.width, 1, RED, vertical=False)
        self.assertLessEqual(abs(edge - 540), 1, "contain must keep the source's own proportions")

    def test_derive_never_replaces_an_existing_file(self) -> None:
        source = self.portrait[0]
        destination = self.derived / "keep.png"
        first = self.cli("derive", str(source.path), str(destination), "--width", "1080",
                         "--height", "1920", "--fit", "cover", "--json")
        self.assertEqual(first.returncode, 0, first.stderr)
        original = destination.read_bytes()
        again = self.cli("derive", str(source.path), str(destination), "--width", "1080",
                         "--height", "1920", "--fit", "cover", "--json")
        self.assertNotEqual(again.returncode, 0, "an existing destination must not be replaced")
        self.assertEqual(destination.read_bytes(), original)
        self.assertEqual([path.name for path in self.derived.iterdir()], ["keep.png"],
                         "a refused derivation must not leave a staging file behind")
        self.assert_pools_untouched()


if __name__ == "__main__":
    unittest.main()
