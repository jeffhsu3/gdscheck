#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 aesc silicon
#
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Write the CFET PDK's static corpus, ``tests/data/cfet/static``.

The corpus is chipforge_cfet's own layouts, and what the KLayout deck the PDK
translates (chipforge_cfet's ``decks/cfet.lydrc``) says when one shape of one of
them is moved, resized, bent or deleted:

* ``<base>.gds.gz``, a base layout: a cell or a small array, flat, on the layers
  the decks read.  Each is clean.
* ``mutants.tsv``, one line per mutant: the base, the shape, what was done to it,
  the rules KLayout reports for it and, where they differ, the rules gdscheck
  reports.  ``tests/cfet.rs`` replays every line.

Each base is copied on a grid, one copy per mutant, and both tools run on the
grid; a copy counts for a rule when the tool reports more markers of it there
than on the untouched copy.  The two tools may differ only where the PDK reads a
rule differently on purpose (docs/source/pdks/cfet.rst): a bend, and GATE.2.  Any
other difference stops the run, and nothing is written.

    python gen/cfet/mutants.py [--thin-bitcell n31p31_lvt=cell.gds ...]

Needs chipforge_cfet importable, ``klayout`` on the path and a built gdscheck
(``cargo build --release``).  The decks are read from this tree, not from the
binary.
"""

from __future__ import annotations

import argparse
import collections
import datetime
import gzip
import random
import re
import subprocess
import tempfile
from pathlib import Path

import gdspy
from chipforge_cfet.cells import CELLS
from chipforge_cfet.sram_compiler import compile_array, compile_thin_array
from chipforge_cfet.tech import LAYERS, Flavor
from chipforge_cfet.verify import DRC_DECK

ROOT = Path(__file__).resolve().parents[2]
STATIC = ROOT / "tests/data/cfet/static"
AMOUNTS = (1, 3, 8)  # nm
GAP = 1500  # nm between copies: past the 1 um GATE.2's missing-gate layer closes over
STAMP = datetime.datetime(2026, 1, 1)  # noqa: DTZ001 - gdspy writes it as given

HEADER = """\
# The CFET mutants (gen/cfet/mutants.py).  One shape of a base layout, static/<base>.gds.gz,
# is moved, resized, bent or deleted; the line says which rules that breaks.
#
#   base  layer  box (x0 y0 x1 y1, nm)  mutation (nm)  klayout  gdscheck
#
# klayout: what chipforge_cfet's cfet.lydrc reports, `-` for nothing.  gdscheck: what
# this PDK reports, `=` where that is the same.  The two differ only on a bend and on
# GATE.2 (docs/source/pdks/cfet.rst).
"""


def checked_layers() -> list[str]:
    """The layers the PDK's decks read, as pdk.yml lists them."""
    text = (ROOT / "pdks/cfet/pdk.yml").read_text()
    return re.findall(r"^  - name: (\w+)\n    gds_layer:", text, re.MULTILINE)


def reading_differs() -> set[str]:
    """The rules gdscheck reads differently on purpose: the bends, and GATE.2."""
    bends = set()
    for deck in (ROOT / "pdks/cfet/decks").glob("*.yml"):
        bends.update(
            re.findall(
                r"- id: (\S+)\n\s+check: forbidden\n\s+layers: \[\w+Bent\]",
                deck.read_text(),
            )
        )
    return bends | {"GATE.2"}


def flat(cell: gdspy.Cell, layers: list[str]) -> dict[str, list[tuple[float, ...]]]:
    """The cell's rectangles on the checked layers, by layer name."""
    names = {LAYERS[name]: name for name in layers}
    out: dict[str, list[tuple[float, ...]]] = {}
    for spec, polygons in cell.get_polygons(by_spec=True).items():
        if spec not in names:
            continue
        for p in polygons:
            assert len(p) == 4, (names[spec], p)
            box = (p[:, 0].min(), p[:, 1].min(), p[:, 0].max(), p[:, 1].max())
            # On the 0.5 nm grid the library is written to: an array's placements
            # leave a float's dust on a coordinate.
            out.setdefault(names[spec], []).append(
                tuple(round(float(v) * 2) / 2 for v in box)
            )
    return {name: out[name] for name in layers if name in out}


def routing() -> dict[str, list[tuple[float, ...]]]:
    """V1, M2 and DUMMY_T, which no cell of the library draws."""
    out = collections.defaultdict(list)
    for x in (0, 28, 56):
        out["M1"].append((x - 7, 0, x + 7, 110))
    out["M1"] += [(77, 0, 91, 40), (77, 60, 91, 110)]
    for y in (20, 44, 68):
        out["M2"].append((-20, y - 6, 100, y + 6))
    out["M2"] += [(-20, 86, 20, 98), (37, 86, 100, 98)]
    for x, y in ((0, 20), (28, 44), (56, 68)):
        out["V1"].append((x - 7, y - 6, x + 7, y + 6))
    for x in (200, 242, 284):
        out["GATE"].append((x - 7, 0, x + 7, 100))
    out["DUMMY_T"] += [(193, 20, 207, 60), (277, 20, 291, 60)]
    out["ACT_T"].append((200, 30, 284, 50))
    return dict(out)


def bases(layers: list[str], thin_bitcells: dict[str, Path]):
    """Every base layout by name: the library's cells in both sheet widths, an array
    of each bitcell, any thin bitcell handed in, and the routing pattern."""

    def top(result):
        return flat(result.library.cells[result.top], layers)

    out = {}
    for flavor in (Flavor(), Flavor("w13", "w13")):
        for build in CELLS.values():
            view = build(flavor)
            out[view.name] = flat(view.cell, layers)
    out["row_array_3x2"] = top(compile_array(3, 2, Flavor(), 1))
    out["thin_array_2x2"] = top(compile_thin_array(2, 2, Flavor()))
    for suffix, gds in thin_bitcells.items():
        match = re.fullmatch(r"n(13|31)p(13|31)_(\w+)", suffix)
        if not match:
            raise SystemExit(f"--thin-bitcell: {suffix!r} is not n<top>p<bottom>_<vt>")
        flavor = Flavor(f"w{match[1]}", f"w{match[2]}", match[3])
        out[f"thin_array_2x2_cpcell_{suffix}"] = top(
            compile_thin_array(2, 2, flavor, gds)
        )
    out["routing"] = {name: boxes for name, boxes in routing().items()}
    return out


def mutations(box):
    """(name, points) for every mutation of a box; no points deletes it."""
    x0, y0, x1, y1 = box

    def rect(a, b, c, d):
        return [(a, b), (c, b), (c, d), (a, d)]

    yield "delete", None
    for d in AMOUNTS:
        yield f"shift x+{d}", rect(x0 + d, y0, x1 + d, y1)
        yield f"shift x-{d}", rect(x0 - d, y0, x1 - d, y1)
        yield f"shift y+{d}", rect(x0, y0 + d, x1, y1 + d)
        yield f"shift y-{d}", rect(x0, y0 - d, x1, y1 - d)
        yield f"grow left {d}", rect(x0 - d, y0, x1, y1)
        yield f"grow right {d}", rect(x0, y0, x1 + d, y1)
        yield f"grow bottom {d}", rect(x0, y0 - d, x1, y1)
        yield f"grow top {d}", rect(x0, y0, x1, y1 + d)
        if x1 - x0 > d:
            yield f"shrink left {d}", rect(x0 + d, y0, x1, y1)
            yield f"shrink right {d}", rect(x0, y0, x1 - d, y1)
        if y1 - y0 > d:
            yield f"shrink bottom {d}", rect(x0, y0 + d, x1, y1)
            yield f"shrink top {d}", rect(x0, y0, x1, y1 - d)
            # A d x d step out of the lower right corner.
            yield (
                f"bend {d}",
                [
                    (x0, y0),
                    (x1 + d, y0),
                    (x1 + d, y0 + d),
                    (x1, y0 + d),
                    (x1, y1),
                    (x0, y1),
                ],
            )


def plan(boxes_by_layer, budget, rng):
    """(layer, index, mutation, points) for about ``budget`` mutants, spread evenly
    over the layers the base draws."""
    per_layer = max(8, budget // len(boxes_by_layer))
    out = []
    for name, boxes in boxes_by_layer.items():
        every = [
            (name, i, mutation, points)
            for i in range(len(boxes))
            for mutation, points in mutations(boxes[i])
        ]
        out += rng.sample(every, min(per_layer, len(every)))
    return out


def write_gds(path: Path, polygons) -> None:
    """One flat cell, TOP, of (layer name, points) in nm on a 0.5 nm grid."""
    cell = gdspy.Cell("TOP", exclude_from_current=True)
    for name, points in polygons:
        layer, datatype = LAYERS[name]
        cell.add(gdspy.Polygon(points, layer=layer, datatype=datatype))
    library = gdspy.GdsLibrary(unit=1e-9, precision=5e-10)
    library.add(cell)
    library.write_gds(str(path), timestamp=STAMP)


def base_polygons(boxes_by_layer):
    for name, boxes in boxes_by_layer.items():
        for x0, y0, x1, y1 in boxes:
            yield name, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def write_grid(path: Path, boxes_by_layer, copies):
    """The base, then one copy per mutant, on a grid.  Returns the grid's frame."""
    xs = [v for boxes in boxes_by_layer.values() for b in boxes for v in (b[0], b[2])]
    ys = [v for boxes in boxes_by_layer.values() for b in boxes for v in (b[1], b[3])]
    px, py = max(xs) - min(xs) + GAP, max(ys) - min(ys) + GAP
    side = int(len(copies) ** 0.5) + 1
    polygons = []
    for n, copy in enumerate([None, *copies]):
        dx, dy = (n % side) * px, (n // side) * py
        for name, boxes in boxes_by_layer.items():
            for i, (x0, y0, x1, y1) in enumerate(boxes):
                points = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                if copy and copy[0] == name and copy[1] == i:
                    points = copy[3]
                if points:
                    polygons.append((name, [(x + dx, y + dy) for x, y in points]))
    write_gds(path, polygons)
    return min(xs) - GAP / 2, min(ys) - GAP / 2, px, py, side


FIRST = re.compile(r"\(\s*(-?[\d.]+)\s*,\s*(-?[\d.]+)")


def tally(report: Path, frame):
    """{copy: {rule: markers}} from a report database."""
    ox, oy, px, py, side = frame
    out = collections.defaultdict(collections.Counter)
    for item in re.finditer(r"<item>(.*?)</item>", report.read_text(), re.DOTALL):
        rule = re.search(r"<category>'?([^'<]+)'?</category>", item[1])[1]
        value = re.search(r"<value>(.*?)</value>", item[1], re.DOTALL)[1]
        x, y = map(float, FIRST.search(value).groups())
        copy = int((y * 1000 - oy) // py) * side + int((x * 1000 - ox) // px)
        out[copy][rule] += 1
    return out


def flagged(counts, n) -> list[str]:
    return sorted(rule for rule, k in counts[n].items() if k > counts[0][rule])


def run_base(name, boxes_by_layer, budget, seed, gdscheck: Path, work: Path):
    """The mutants of one base as table rows."""
    copies = plan(boxes_by_layer, budget, random.Random(f"{seed}:{name}"))
    gds = work / f"{name}.gds"
    frame = write_grid(gds, boxes_by_layer, copies)
    k_report, g_report = work / f"{name}.k.lyrdb", work / f"{name}.g.lyrdb"
    subprocess.run(
        ["klayout", "-b", "-r", str(DRC_DECK), "-rd", f"in_gds={gds}"]
        + ["-rd", "topcell=TOP", "-rd", f"report_file={k_report}"],
        check=True,
        capture_output=True,
    )
    done = subprocess.run(
        [str(gdscheck), "--pdk-path", str(ROOT / "pdks"), "run", "--input", str(gds)]
        + ["--process", "cfet", "--suite", "main", "--topcell", "TOP"]
        + ["--report", str(g_report)],
        capture_output=True,
        text=True,
        check=False,  # 2 says it found violations
    )
    if done.returncode not in (0, 2):
        raise SystemExit(done.stdout[-2000:] + done.stderr[-2000:])
    k, g = tally(k_report, frame), tally(g_report, frame)
    if g[0]:
        raise SystemExit(f"{name}: gdscheck flags the untouched layout: {dict(g[0])}")
    if set(k[0]) - {"GATE.2"}:
        raise SystemExit(f"{name}: KLayout flags the untouched layout: {dict(k[0])}")
    rows = []
    for n, (layer, i, mutation, _) in enumerate(copies, 1):
        box = " ".join(f"{v:g}" for v in boxes_by_layer[layer][i])
        rows.append((name, layer, box, mutation, flagged(k, n), flagged(g, n)))
    return rows


def main(argv=None) -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--thin-bitcell",
        action="append",
        default=[],
        metavar="FLAVOR=GDS",
        help="another thin bitcell to array, e.g. n31p31_lvt=cpcell.gds",
    )
    parser.add_argument("--budget", type=int, default=400, help="mutants per base")
    parser.add_argument("--seed", default="7")
    parser.add_argument(
        "--gdscheck", type=Path, default=ROOT / "target/release/gdscheck"
    )
    args = parser.parse_args(argv)
    thin = {}
    for spec in args.thin_bitcell:
        suffix, _, gds = spec.partition("=")
        thin[suffix] = Path(gds)

    layers = checked_layers()
    differs = reading_differs()
    every = bases(layers, thin)
    rows = []
    with tempfile.TemporaryDirectory() as work:
        for name, boxes_by_layer in every.items():
            found = run_base(
                name, boxes_by_layer, args.budget, args.seed, args.gdscheck, Path(work)
            )
            print(f"{name}: {len(found)} mutants", flush=True)
            rows += found

    stray = [r for r in rows if (set(r[4]) ^ set(r[5])) - differs]
    for name, layer, box, mutation, k, g in stray:
        print(f"{name} {layer} [{box}] {mutation}: klayout {k}, gdscheck {g}")
    if stray:
        raise SystemExit(
            f"{len(stray)} mutants differ outside the bends and GATE.2; nothing written"
        )

    STATIC.mkdir(parents=True, exist_ok=True)
    for old in STATIC.glob("*.gds.gz"):
        old.unlink()
    with tempfile.TemporaryDirectory() as work:
        for name, boxes_by_layer in every.items():
            gds = Path(work) / f"{name}.gds"
            write_gds(gds, base_polygons(boxes_by_layer))
            # No name and no time in the archive, so the same layout is the same file.
            with (
                open(STATIC / f"{name}.gds.gz", "wb") as raw,
                gzip.GzipFile(fileobj=raw, mode="wb", mtime=0, filename="") as gz,
            ):
                gz.write(gds.read_bytes())
    lines = [HEADER]
    for name, layer, box, mutation, k, g in rows:
        theirs = ",".join(k) or "-"
        ours = "=" if k == g else (",".join(g) or "-")
        lines.append("\t".join((name, layer, box, mutation, theirs, ours)) + "\n")
    (STATIC / "mutants.tsv").write_text("".join(lines))
    same = sum(k == g for *_, k, g in rows)
    print(f"{len(rows)} mutants of {len(every)} bases, {same} read alike by both tools")


if __name__ == "__main__":
    main()
