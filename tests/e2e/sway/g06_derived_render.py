#!/usr/bin/env python3
"""Derived G-06 assets rendered by the real CLI on isolated headless Sway outputs.

For each output of the Epic #60 desktop (3840x2160 landscape, 1080x1920
portrait) the journey runs the real ezwallpaper CLI end to end: a synthetic
local pool is filtered by decoded pixel floors (``rotate next --dry-run
--json``), the selected file is derived to the exact pixel size of the output
(``derive --fit cover``), the derived file is applied (``ezwallpaper apply``,
real swaybg) on a private headless Sway output of exactly that mode, and the
compositor framebuffer is read back with grim. The frame must show the derived
geometry, a centred crop, and not the source stretched onto the output.

Never connects to an ambient Wayland display or touches user wallpaper files.
This is virtual Sway/pixman evidence: NOT niri, Noctalia, GPU or physical
display evidence, and it says nothing about live providers.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import struct
import subprocess
import tempfile
import time
import zlib

from run import E2EFailure, apply_wallpaper, parse_ppm, run, stop_group, wait_for_sway

Color = tuple[int, int, int]

RED: Color = (200, 40, 40)
GREEN: Color = (40, 200, 40)
BLUE: Color = (40, 40, 200)
WHITE: Color = (230, 230, 230)
PURPLE: Color = (120, 30, 160)
TEAL: Color = (30, 160, 120)
CYAN: Color = (20, 200, 240)

# The source bands do not sit at the same relative positions as the derived
# bands: a centred crop moves every edge away from where a stretched source
# would draw it. (An edge in the exact middle of the source would keep its
# position under both, so none is placed there.)
LANDSCAPE_STOPS = ((0, RED), (640, GREEN), (1536, BLUE), (3200, WHITE))
PORTRAIT_STOPS = ((0, PURPLE), (1024, TEAL), (2048, CYAN))
OUTPUTS = (
    {"name": "DP-1", "pool": "landscape", "mode": (3840, 2160), "axis": "x",
     "source_size": (4096, 2160), "stops": LANDSCAPE_STOPS},
    {"name": "HDMI-A-1", "pool": "portrait", "mode": (1080, 1920), "axis": "y",
     "source_size": (1440, 3200), "stops": PORTRAIT_STOPS},
)

# Framebuffer samples may differ from the derived file by a few levels at most.
CHANNEL_TOLERANCE = 4
MIN_INTERIOR_COVERAGE = 0.99
EDGE_DEPARTURE = 24  # a sample this far from a band's colour has left the band
EDGE_TOLERANCE = 1  # px: an unscaled crop keeps band edges sharp
SCALED_EDGE_TOLERANCE = 4  # px: Lanczos3 resampling softens a band edge
BASELINE_COVERAGE = 0.97
FRAME_DEADLINE = 30  # seconds: a 4K pixman frame and capture are not instant


class Bands:
    """A synthetic RGB image of solid bands plus an analytic colour model.

    ``stops`` are ``(start, colour)`` pairs along ``axis`` ("x" or "y"); the
    first stop starts at 0 and each band runs to the next stop or the image
    edge. ``color_at`` models the pixels, so a framebuffer can be checked
    without decoding the file the CLI reads.
    """

    def __init__(self, path: Path, size: tuple[int, int], axis: str,
                 stops: tuple[tuple[int, Color], ...]) -> None:
        if axis not in ("x", "y") or stops[0][0] != 0:
            raise ValueError("stops must start at 0 along x or y")
        if any(first[0] >= second[0] for first, second in zip(stops, stops[1:])):
            raise ValueError("band starts must increase")
        if any(start >= size[0 if axis == "x" else 1] for start, _ in stops[1:]):
            raise ValueError("a band edge lies outside the image")
        self.path = path
        self.width, self.height = size
        self.axis = axis
        self.stops = stops
        self.content_id = ""

    @property
    def boundaries(self) -> tuple[int, ...]:
        return tuple(start for start, _ in self.stops[1:])

    def color_at(self, x: int, y: int) -> Color:
        position = x if self.axis == "x" else y
        color = self.stops[0][1]
        for start, candidate in self.stops:
            if start <= position:
                color = candidate
        return color

    def write(self) -> None:
        """Write the image as an opaque 8-bit RGB PNG."""
        starts = [start for start, _ in self.stops] + [self.width]
        striped = b"".join(
            bytes(color) * (end - start)
            for (start, color), end in zip(self.stops, starts[1:])
        )
        rows: list[bytes] = []
        for y in range(self.height):
            if self.axis == "x":
                row = striped
            else:
                row = bytes(self.color_at(0, y)) * self.width
            rows.append(b"\x00" + row)
        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 2, 0, 0, 0)
        self.path.write_bytes(
            b"\x89PNG\r\n\x1a\n"
            + _chunk(b"IHDR", header)
            + _chunk(b"IDAT", zlib.compress(b"".join(rows), 6))
            + _chunk(b"IEND", b"")
        )
        self.content_id = "sha256:" + hashlib.sha256(self.path.read_bytes()).hexdigest()


def _chunk(kind: bytes, body: bytes) -> bytes:
    return (struct.pack(">I", len(body)) + kind + body
            + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF))


def cover_model(source: Bands, width: int, height: int) -> tuple[float, int, int]:
    """Scale and crop offsets of ``DynamicImage::resize_to_fill`` (image 0.25.10).

    The source is scaled uniformly by the larger of ``width / source_width`` and
    ``height / source_height``, each scaled edge is rounded to the nearest
    pixel, and the centred ``width`` x ``height`` window is kept.
    """
    ratio = max(width / source.width, height / source.height)
    scaled_width = max(1, int(source.width * ratio + 0.5))
    scaled_height = max(1, int(source.height * ratio + 0.5))
    return ratio, (scaled_width - width) // 2, (scaled_height - height) // 2


def _offset_along_axis(source: Bands, offset_x: int, offset_y: int) -> int:
    return offset_x if source.axis == "x" else offset_y


def derived_position(source: Bands, boundary: int, width: int, height: int) -> float:
    """Where a source band edge lands in the derived image."""
    ratio, offset_x, offset_y = cover_model(source, width, height)
    return boundary * ratio - _offset_along_axis(source, offset_x, offset_y)


def stretched_position(source: Bands, boundary: int, width: int, height: int) -> float:
    """Where the same edge would land if the whole source were stretched."""
    extent = width if source.axis == "x" else height
    source_extent = source.width if source.axis == "x" else source.height
    return boundary * extent / source_extent


def edge_tolerance(source: Bands, width: int, height: int) -> int:
    ratio = cover_model(source, width, height)[0]
    return SCALED_EDGE_TOLERANCE if ratio != 1 else EDGE_TOLERANCE


def assert_fixtures_discriminate(outputs: tuple[dict, ...] = OUTPUTS) -> None:
    """Refuse fixtures whose cropped and stretched band edges coincide."""
    for spec in outputs:
        source = Bands(Path("unused"), spec["source_size"], spec["axis"], spec["stops"])
        width, height = spec["mode"]
        tolerance = edge_tolerance(source, width, height)
        for boundary in source.boundaries:
            cropped = derived_position(source, boundary, width, height)
            stretched = stretched_position(source, boundary, width, height)
            if abs(cropped - stretched) <= 2 * tolerance:
                raise E2EFailure(
                    f"{spec['name']}: edge {boundary} cannot tell a crop ({cropped:.0f})"
                    f" from a stretched source ({stretched:.0f})"
                )


def frame_report(frame: bytes, source: Bands, width: int, height: int) -> dict:
    """Compare a P6 framebuffer with the centred-crop model of ``source``."""
    frame_width, frame_height, pixels = parse_ppm(frame)
    if (frame_width, frame_height) != (width, height):
        raise E2EFailure(
            f"wrong framebuffer dimensions: {frame_width}x{frame_height} != {width}x{height}"
        )
    ratio, offset_x, offset_y = cover_model(source, width, height)
    guard = int(6 / ratio) + 2
    matching = sampled = 0
    for y in range(17, height, max(1, height // 30)):
        for x in range(19, width, max(1, width // 40)):
            source_x = int((x + offset_x) / ratio)
            source_y = int((y + offset_y) / ratio)
            expected = source.color_at(source_x, source_y)
            if any(source.color_at(
                    min(source.width - 1, max(0, source_x + dx)),
                    min(source.height - 1, max(0, source_y + dy))) != expected
                   for dx, dy in ((guard, 0), (-guard, 0), (0, guard), (0, -guard))):
                continue  # resampling blends the two bands around an edge
            offset = (y * width + x) * 3
            sampled += 1
            if all(abs(pixels[offset + i] - expected[i]) <= CHANNEL_TOLERANCE for i in range(3)):
                matching += 1
    return {
        "interior_coverage": round(matching / sampled, 4) if sampled else 0.0,
        "samples": sampled,
        "edges": _band_edges(pixels, width, height, source, guard),
    }


def _band_edges(pixels: bytes, width: int, height: int, source: Bands,
                guard: int) -> dict[str, int | None]:
    """Positions of the colour transitions along the middle row or column.

    Each edge is where the frame stops showing the colour it had after the
    previous edge, so a position does not depend on which colours are shown.
    A transition that is not found is ``None``.
    """
    length = width if source.axis == "x" else height
    position = 0
    edges: dict[str, int | None] = {}
    for boundary in source.boundaries:
        x, y = (position, height // 2) if source.axis == "x" else (width // 2, position)
        offset = (y * width + x) * 3
        reference = pixels[offset: offset + 3]
        found = None
        while position < length:
            x, y = (position, height // 2) if source.axis == "x" else (width // 2, position)
            offset = (y * width + x) * 3
            if any(abs(pixels[offset + i] - reference[i]) > EDGE_DEPARTURE for i in range(3)):
                found = position
                break
            position += 1
        edges[str(boundary)] = found
        if found is None:
            break
        # Step past the softened transition before looking for the next one.
        position = min(length - 1, found + guard)
    for boundary in source.boundaries[len(edges):]:
        edges[str(boundary)] = None
    return edges


def judge(report: dict, source: Bands, width: int, height: int) -> None:
    """Raise ``E2EFailure`` naming every way the framebuffer is not the derived image."""
    problems = []
    coverage = report["interior_coverage"]
    tolerance = edge_tolerance(source, width, height)
    for boundary in source.boundaries:
        expected = derived_position(source, boundary, width, height)
        measured = report["edges"][str(boundary)]
        if measured is None or abs(measured - expected) > tolerance:
            problems.append(
                f"band edge at source {boundary} measured at {measured},"
                f" expected {expected:.0f} +/- {tolerance} px"
            )
    if coverage < MIN_INTERIOR_COVERAGE:
        problems.append(f"interior coverage {coverage:.4f} below {MIN_INTERIOR_COVERAGE}")
    if problems:
        raise E2EFailure("; ".join(problems))


def check_output_mode(outputs: list[dict], mode: tuple[int, int]) -> None:
    """Refuse to infer the virtual output's mode from the Sway config alone."""
    if len(outputs) != 1 or outputs[0].get("name") != "HEADLESS-1" or not outputs[0].get("active"):
        raise E2EFailure("expected exactly one active isolated Sway output named HEADLESS-1")
    current = outputs[0].get("current_mode") or {}
    if (current.get("width"), current.get("height")) != mode:
        raise E2EFailure(
            f"Sway output mode {current.get('width')}x{current.get('height')} != {mode[0]}x{mode[1]}"
        )


def center_color(frame: bytes) -> Color:
    width, height, pixels = parse_ppm(frame)
    offset = ((height // 2) * width + width // 2) * 3
    return (pixels[offset], pixels[offset + 1], pixels[offset + 2])


def uniform_coverage(frame: bytes, rgb: Color) -> float:
    """Fraction of a sampled grid that is one colour, for a baseline frame."""
    width, height, pixels = parse_ppm(frame)
    stride = max(1, min(width, height) // 65)
    matching = sampled = 0
    for y in range(0, height, stride):
        for x in range(0, width, stride):
            offset = (y * width + x) * 3
            sampled += 1
            if all(abs(pixels[offset + i] - rgb[i]) <= 9 for i in range(3)):
                matching += 1
    return matching / sampled


def _isolated_env(root: Path, runtime: Path) -> dict[str, str]:
    env = os.environ.copy()
    for key in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK", "DISPLAY",
                "DBUS_SESSION_BUS_ADDRESS", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"):
        env.pop(key, None)
    for name in ("config", "data", "cache"):
        (root / name).mkdir()
    env.update({
        "HOME": str(root),
        "XDG_CONFIG_HOME": str(root / "config"),
        "XDG_DATA_HOME": str(root / "data"),
        "XDG_CACHE_HOME": str(root / "cache"),
        # Deliberately absent: a dry-run must not create it.
        "XDG_STATE_HOME": str(root / "xdg-state"),
        "XDG_RUNTIME_DIR": str(runtime),
    })
    return env


def _cli(binary: Path, env: dict, cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
    try:
        result = subprocess.run([str(binary), *args], cwd=cwd, env=env, capture_output=True,
                                text=True, timeout=240, check=False)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise E2EFailure(f"ezwallpaper {args[0]} could not run or timed out") from error
    if result.returncode != 0:
        raise E2EFailure(
            f"ezwallpaper {' '.join(args[:2])} exited {result.returncode}: {result.stderr[-600:]}"
        )
    return result


def prepare(binary: Path, root: Path) -> list[dict]:
    """Select and derive through the real CLI; no desktop command can run here."""
    state = root / "state" / "rotation.json"
    state.parent.mkdir()
    empty_path = root / "no-executables-on-path"
    empty_path.mkdir()
    runtime = root / "offline-runtime"
    runtime.mkdir(mode=0o700)
    env = _isolated_env(root, runtime)
    env["PATH"] = str(empty_path)

    outputs = []
    originals: dict[Path, str] = {}
    for spec in OUTPUTS:
        pool = root / spec["pool"]
        pool.mkdir()
        source_width, source_height = spec["source_size"]
        source = Bands(
            pool / f"{spec['pool']}-{source_width}x{source_height}.png",
            spec["source_size"], spec["axis"], spec["stops"],
        )
        source.write()
        # A pool that also holds an undersized and an undecodable file proves
        # that selection honours the decoded floors instead of taking any file.
        small_width, small_height = spec["mode"][0] // 2, spec["mode"][1] // 2
        small_split = small_width // 2 if spec["axis"] == "x" else small_height // 2
        Bands(
            pool / f"small-{small_width}x{small_height}.png",
            (small_width, small_height), spec["axis"], ((0, RED), (small_split, BLUE)),
        ).write()
        corrupt = pool / "corrupt.png"
        corrupt.write_bytes(b"this is not an image")
        originals.update({path: hashlib.sha256(path.read_bytes()).hexdigest()
                          for path in sorted(pool.iterdir())})
        outputs.append({**spec, "source": source})

    profile = root / "rotation.json"
    profile.write_text(json.dumps({
        "schema_version": 1, "owner": "ezwallpaper",
        "outputs": [{"name": spec["name"], "dir": spec["pool"],
                     "min_width": spec["mode"][0], "min_height": spec["mode"][1]}
                    for spec in outputs],
    }), encoding="utf-8")
    planned = _cli(binary, env, root, "rotate", "next", "--profile", str(profile), "--state",
                   str(state), "--epoch", "500000", "--dry-run", "--json")
    decisions = {entry["output"]: entry for entry in json.loads(planned.stdout)["outputs"]}
    skipped = [line for line in planned.stderr.splitlines() if "skipping undecodable" in line]
    if len(skipped) != len(outputs) or "corrupt.png" not in planned.stderr:
        raise E2EFailure(f"expected {len(outputs)} undecodable pool files to be skipped: {planned.stderr[-600:]}")

    derived_dir = root / "derived"
    derived_dir.mkdir()
    for output in outputs:
        width, height = output["mode"]
        entry = decisions[output["name"]]
        selected = Path(entry["path"] or "").resolve()
        if entry["decision"] != "select" or selected != output["source"].path.resolve():
            raise E2EFailure(
                f"{output['name']} selected {entry['decision']} {selected.name},"
                " not its floor-eligible file"
            )
        digest = hashlib.sha256(selected.read_bytes()).hexdigest()
        if entry["content_id"] != "sha256:" + digest:
            raise E2EFailure(f"{output['name']} reported a content ID that is not the file's SHA-256")
        destination = derived_dir / f"{output['name']}-{width}x{height}.png"
        report = json.loads(_cli(
            binary, env, root, "derive", str(selected), str(destination), "--width", str(width),
            "--height", str(height), "--fit", "cover", "--format", "png", "--json",
        ).stdout)
        derived_digest = hashlib.sha256(destination.read_bytes()).hexdigest()
        expected = {"schema_version": 1, "width": width, "height": height, "fit": "cover",
                    "format": "png", "source_content_id": "sha256:" + digest,
                    "content_id": "sha256:" + derived_digest}
        for key, value in expected.items():
            if report.get(key) != value:
                raise E2EFailure(f"derive reported {key}={report.get(key)!r}, expected {value!r}")
        if Path(report["path"]).resolve() != destination.resolve():
            raise E2EFailure("derive reported a path other than its destination")
        output.update(selected=selected, derived=destination,
                      source_content_id="sha256:" + digest, derived_content_id=report["content_id"])

    for path, digest in originals.items():
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise E2EFailure(f"pool file {path.name} changed")
    if state.exists() or state.with_name(state.name + ".lock").exists() or (root / "xdg-state").exists():
        raise E2EFailure("a dry-run must not create rotation state")
    return outputs


def _capture(root: Path, name: str, env: dict) -> bytes:
    file = root / f"{name}.ppm"
    run(["grim", "-o", "HEADLESS-1", "-t", "ppm", str(file)], env=env, timeout=30)
    return file.read_bytes()


def _save_png(artifacts: Path, name: str, env: dict) -> None:
    run(["grim", "-o", "HEADLESS-1", "-t", "png", str(artifacts / f"{name}.png")], env=env, timeout=30)


def _wait_for_frame(root: Path, artifacts: Path, tag: str, output: dict, env: dict) -> dict:
    """Poll the real framebuffer until it shows the derived asset, or fail."""
    width, height = output["mode"]
    deadline, last = time.monotonic() + FRAME_DEADLINE, "no screenshot"
    while time.monotonic() < deadline:
        try:
            report = frame_report(_capture(root, "applied", env), output["source"], width, height)
            try:
                judge(report, output["source"], width, height)
            except E2EFailure as error:
                last = str(error)
            else:
                _save_png(artifacts, f"{tag}-applied", env)
                return report
        except (OSError, E2EFailure) as error:
            last = str(error)
        time.sleep(0.5)
    try:
        _save_png(artifacts, f"{tag}-last-failure", env)
    except (OSError, E2EFailure):
        pass
    raise E2EFailure(f"{tag}: derived asset not visible on the framebuffer: {last}")


def _wait_for_baseline(root: Path, artifacts: Path, tag: str, baseline: Color, env: dict) -> None:
    deadline, last = time.monotonic() + 15, "no screenshot"
    while time.monotonic() < deadline:
        try:
            coverage = uniform_coverage(_capture(root, "baseline", env), baseline)
            last = f"baseline coverage {coverage:.4f}"
            if coverage >= BASELINE_COVERAGE:
                _save_png(artifacts, f"{tag}-baseline-after", env)
                return
        except (OSError, E2EFailure) as error:
            last = str(error)
        time.sleep(0.3)
    raise E2EFailure(f"{tag}: compositor baseline did not return: {last}")


def render(binary: Path, output: dict, artifacts: Path) -> dict:
    """Apply the derived asset with the real CLI on one isolated Sway output."""
    width, height = output["mode"]
    tag = f"{output['name']}-{width}x{height}"
    with tempfile.TemporaryDirectory(prefix="ezwallpaper-g06-sway-") as temp:
        root = Path(temp)
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        (root / "sway.conf").write_text(
            f"# Disposable {width}x{height} virtual Wayland output. No autostart, no bar.\n"
            f"output HEADLESS-1 resolution {width}x{height}\nxwayland disable\nfont pango:monospace 8\n",
            encoding="utf-8",
        )
        env = _isolated_env(root, runtime)
        env.update({"XDG_CURRENT_DESKTOP": "sway", "XDG_SESSION_TYPE": "wayland",
                    "WLR_BACKENDS": "headless", "WLR_HEADLESS_OUTPUTS": "1",
                    "WLR_RENDERER": "pixman", "WLR_LIBINPUT_NO_DEVICES": "1"})
        groups: list[int] = []
        with (artifacts / f"sway-{tag}.log").open("wb") as logfile:
            try:
                sway = subprocess.Popen(
                    ["sway", "-d", "-c", str(root / "sway.conf")], env=env,
                    stdin=subprocess.DEVNULL, stdout=logfile, stderr=subprocess.STDOUT,
                    start_new_session=True,
                )
            except OSError as error:
                raise E2EFailure("could not start isolated Sway") from error
            try:
                wait_for_sway(sway, runtime, env)
                check_output_mode(json.loads(run(["swaymsg", "-t", "get_outputs"], env=env).stdout),
                                  output["mode"])
                doctor = run([str(binary), "doctor"], env=env).stdout
                if b"adapter: swaybg" not in doctor or b"available: true" not in doctor:
                    raise E2EFailure("doctor did not select the real swaybg adapter")
                before = _capture(root, "baseline-before", env)
                baseline = center_color(before)
                if uniform_coverage(before, baseline) < BASELINE_COVERAGE:
                    raise E2EFailure(f"{tag}: compositor background is not uniform before apply")
                if any(max(abs(baseline[i] - color[i]) for i in range(3)) <= 9
                       for _, color in output["source"].stops):
                    raise E2EFailure(f"{tag}: baseline equals a fixture colour")
                group = apply_wallpaper(binary, output["derived"], env)
                groups.append(group)
                report = _wait_for_frame(root, artifacts, tag, output, env)
                stop_group(group)
                groups.remove(group)
                _wait_for_baseline(root, artifacts, tag, baseline, env)
                return {
                    "output": output["name"], "mode": [width, height], "applied": str(output["derived"].name),
                    "source_content_id": output["source_content_id"],
                    "derived_content_id": output["derived_content_id"], **report,
                }
            finally:
                for group in groups:
                    stop_group(group)
                try:
                    run(["swaymsg", "exit"], env=env, timeout=3)
                except E2EFailure:
                    pass
                if sway.poll() is None:
                    try:
                        sway.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        os.killpg(sway.pid, signal.SIGTERM)
                        try:
                            sway.wait(timeout=3)
                        except subprocess.TimeoutExpired:
                            os.killpg(sway.pid, signal.SIGKILL)
                            sway.wait(timeout=3)


def new_verdict() -> dict:
    return {"schema_version": 1, "backend": "Sway/headless pixman",
            "tested_noctalia": False, "tested_niri": False, "physical_display": False,
            "rendered": False, "results": [], "status": "FAILED"}


def execute(binary: Path, artifacts: Path, verdict: dict, *, prepare_only: bool) -> None:
    """Fill ``verdict`` with the journey's observations, or raise."""
    assert_fixtures_discriminate()
    with tempfile.TemporaryDirectory(prefix="ezwallpaper-g06-") as temp:
        outputs = prepare(binary, Path(temp))
        verdict["results"] = [
            {"output": output["name"], "mode": list(output["mode"]),
             "selected": output["source"].path.name, "source_size": list(output["source_size"]),
             "source_content_id": output["source_content_id"],
             "derived_content_id": output["derived_content_id"], "render": None}
            for output in outputs
        ]
        if prepare_only:
            verdict["status"] = "PREPARED"
            return
        verdict["sway"] = run(["sway", "--version"], env=os.environ.copy()).stdout.decode(errors="replace").strip()
        for result, output in zip(verdict["results"], outputs):
            result["render"] = render(binary, output, artifacts)
    verdict.update(rendered=True, status="PASS")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--artifact-dir", type=Path, required=True)
    parser.add_argument("--prepare-only", action="store_true",
                        help="stop after selection and derivation; renders nothing and proves no pixel")
    args = parser.parse_args()
    artifacts = args.artifact_dir.resolve()
    artifacts.mkdir(parents=True, exist_ok=True)
    verdict = new_verdict()
    code = 0
    try:
        binary = args.binary.resolve(strict=True)
        if not binary.is_file():
            raise E2EFailure("CLI binary is not a regular file")
        execute(binary, artifacts, verdict, prepare_only=args.prepare_only)
    except (E2EFailure, OSError, ValueError, KeyError, TypeError) as error:
        verdict["reason"] = str(error)
        code = 1
    (artifacts / "g06-derived-render-result.json").write_text(json.dumps(verdict, indent=2) + "\n",
                                                              encoding="utf-8")
    print(json.dumps(verdict), flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
