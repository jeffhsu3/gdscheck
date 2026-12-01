// SPDX-FileCopyrightText: 2026 aesc silicon
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Generated rule patterns for the CFET PDK, in nm on its 0.5 nm grid.
//!
//! Most of this PDK's test patterns are not drawn here: they are chipforge_cfet's own
//! layouts with one shape at a time moved, resized, bent or deleted
//! (`tests/data/cfet/static`, written by `mutants.py` beside this file), each line of
//! them checked against the KLayout deck the PDK translates. The patterns drawn here
//! are what that corpus cannot hold: the rules no mutant of those layouts breaks, the
//! readings a 1 nm move does not settle - two shapes that abut, overlap or meet at a
//! corner, the rail contacts SDCON.2 exempts - and the two rules the PDK reads
//! differently from the KLayout deck on purpose, a bend and GATE.2.
//!
//! Each pattern writes good/bad GDS fixtures under `tests/data/cfet/generated/<deck>/`.
//! Expectations live in `tests/cfet.rs`. Limits come from chipforge_cfet's
//! `decks/cfet.lydrc`; the generator checks the decks against them, so a value changed
//! in a deck stops it.

use crate::helpers::{library, poly, rect, write_gz};
use gds21::{GdsElement, GdsUnits};
use gdscheck::pdk::{PdkConfig, RuleDefinition};

const DBU: f64 = 0.5;

/// From one island of a pattern to the next, stacked upward: past every spacing a shape
/// answers to. GATE.2's missing-gate layer closes over 1 µm, but along x, between gates
/// that face each other, which gates of two islands never do.
const PITCH: f64 = 1000.0;

/// A box on a layer, `(layer, x0, y0, x1, y1)` in nm from its island's origin.
type Shape<'a> = (&'a str, f64, f64, f64, f64);

/// `v` nm in the units of the shared helpers, which draw in µm on a 1 nm DBU. CFET
/// draws on a 0.5 nm DBU, so each helper nanometre stands for one DBU here, and
/// [`Corpus::write`] stamps the 0.5 nm units on the result.
fn nm(v: f64) -> f64 {
    v * 2.0 / 1000.0
}

/// The smallest `dy` on the grid that puts the corners of two shapes `dx` apart in x
/// at least `limit` apart: `dy` reads clean and `dy` less a DBU does not.
fn corner_rise(limit: f64, dx: f64) -> f64 {
    let mut dy = DBU;
    while dx * dx + dy * dy < limit * limit {
        dy += DBU;
    }
    assert!(dx * dx + (dy - DBU) * (dy - DBU) < limit * limit);
    dy
}

struct Corpus<'a> {
    pdk: &'a PdkConfig,
    rules: Vec<RuleDefinition>,
}

impl Corpus<'_> {
    /// cfet.lydrc's `nm` for rule `id`, after checking every `check` entry of it in the
    /// decks says the same.
    fn src(&self, id: &str, check: &str, nm: f64) -> f64 {
        let found: Vec<_> = self
            .rules
            .iter()
            .filter(|r| r.id == id && r.check == check)
            .collect();
        assert!(!found.is_empty(), "{id} has no {check} entry in any deck");
        for r in found {
            assert!(
                (r.value * 1000.0 - nm).abs() < 1e-6,
                "{id} {check}: deck value is {} nm, cfet.lydrc says {nm} nm",
                r.value * 1000.0
            );
        }
        nm
    }

    fn layer(&self, name: &str) -> (i16, i16) {
        crate::helpers::layer(self.pdk, name)
    }

    fn pattern(&self) -> Pattern<'_> {
        Pattern {
            c: self,
            elems: Vec::new(),
            islands: 0,
        }
    }

    /// Write `pattern` as `<deck>/<name>.<good|bad>.gds.gz`.
    fn write(&self, deck: &str, name: &str, bad: bool, pattern: Pattern<'_>) {
        let mut lib = library("TOP", pattern.elems);
        lib.units = GdsUnits(0.0005, 0.5e-9);
        let dir = format!("tests/data/cfet/generated/{deck}");
        std::fs::create_dir_all(&dir).expect("pattern directory");
        let polarity = if bad { "bad" } else { "good" };
        write_gz(&format!("{dir}/{name}.{polarity}.gds.gz"), lib);
    }
}

/// The islands of one fixture, each drawn from its own origin and stacked upward.
struct Pattern<'a> {
    c: &'a Corpus<'a>,
    elems: Vec<GdsElement>,
    islands: usize,
}

impl Pattern<'_> {
    /// The next island up.
    fn island(mut self, shapes: &[Shape<'_>]) -> Self {
        let y = self.islands as f64 * PITCH;
        self.islands += 1;
        for &(layer, x0, y0, x1, y1) in shapes {
            assert!(x0 < x1 && y0 < y1 && y1 - y0 < PITCH / 2.0, "{layer} box");
            let layer = self.c.layer(layer);
            self.elems
                .push(rect(layer, nm(x0), nm(y0 + y), nm(x1), nm(y1 + y)));
        }
        self
    }

    /// A polygon on the island last started, closed for you.
    fn poly(mut self, layer: &str, pts: &[(f64, f64)]) -> Self {
        let y = (self.islands - 1) as f64 * PITCH;
        let pts: Vec<_> = pts.iter().map(|&(px, py)| (nm(px), nm(py + y))).collect();
        self.elems.push(poly(self.c.layer(layer), &pts));
        self
    }
}

pub fn generate(pdk: &PdkConfig) {
    assert_eq!(pdk.name, "CFET", "the PDK is not cfet");
    let rules = pdk
        .decks
        .iter()
        .flat_map(|d| {
            pdk.load_deck(&d.name)
                .unwrap_or_else(|e| panic!("failed to load deck '{}': {e}", d.name))
        })
        .collect();
    let c = Corpus { pdk, rules };
    gate(&c);
    gcut(&c);
    act(&c);
    sdcon(&c);
    deep_vias(&c);
    vbpr(&c);
    vg(&c);
    corners(&c);
    m1(&c);
    v1(&c);
    m2(&c);
}

/// GATE.2 as this PDK reads it: the space between two gates that face each other. A
/// row is clean at its two ends and where a gate runs past its neighbours, which
/// cfet.lydrc's `space(projection) != 28.nm` marks as a side with no gate 28 nm away.
/// A gate half a nanometre off the pitch is too close to one neighbour and leaves more
/// than the space to the other; a gate missing from the row leaves 70 nm, and so does
/// a gate shorter than both its neighbours, past each of its ends.
fn gate(c: &Corpus<'_>) {
    let w = c.src("GATE.1", "exact_width", 14.0);
    let pitch = w + c.src("GATE.2", "min_space", 28.0);
    let row = |ends: &[(f64, f64)], skip: Option<usize>, shift: f64| -> Vec<Shape<'static>> {
        (0..ends.len())
            .filter(|&i| Some(i) != skip)
            .map(|i| {
                let x = i as f64 * pitch + if i == 2 { shift } else { 0.0 };
                ("GATE", x, ends[i].0, x + w, ends[i].1)
            })
            .collect()
    };
    // Five gates, no two neighbours ending in line and none shorter than both of its.
    let rising = [
        (30.0, 60.0),
        (10.0, 80.0),
        (-20.0, 120.0),
        (0.0, 100.0),
        (30.0, 60.0),
    ];
    let notched = [(0.0, 100.0), (10.0, 80.0), (0.0, 100.0)];
    c.write(
        "gate",
        "GATE.2.row",
        false,
        c.pattern().island(&row(&rising, None, 0.0)),
    );
    c.write(
        "gate",
        "GATE.2.row",
        true,
        c.pattern()
            .island(&row(&rising, None, -DBU))
            .island(&row(&rising, Some(2), 0.0))
            .island(&row(&notched, None, 0.0)),
    );
}

/// GCUT against the sheets of either tier: a 42 x 10 nm cut across a gate, a sheet
/// above it.
fn gcut(c: &Corpus<'_>) {
    let s = c.src("GCUT.ACT.1", "min_space", 10.0);
    let h = c.src("GCUT.1", "min_width", 10.0);
    let len = c.src("GCUT.2", "min_width", 42.0);
    let cut = |tier: &'static str, gap: f64| -> [Shape<'static>; 3] {
        [
            ("GCUT", 0.0, 0.0, len, h),
            ("GATE", 14.0, -30.0, 28.0, 70.0),
            (tier, 0.0, h + gap, 84.0, h + gap + 20.0),
        ]
    };

    // GCUT.ACT.1: the vertical space, and the cut that abuts a sheet, which KLayout's
    // `separation` flags and `min_space` alone would pass. The abutting cut also
    // touches the sheet, GCUT.8's violation.
    c.write(
        "gcut",
        "GCUT.ACT.1.space",
        false,
        c.pattern()
            .island(&cut("ACT_T", s))
            .island(&cut("ACT_B", s)),
    );
    c.write(
        "gcut",
        "GCUT.ACT.1.space",
        true,
        c.pattern()
            .island(&cut("ACT_T", s - DBU))
            .island(&cut("ACT_B", s - DBU))
            .island(&cut("ACT_T", 0.0)),
    );

    // GCUT.8: a cut over a sheet. Overlapping shapes answer to no spacing.
    c.write(
        "gcut",
        "GCUT.8.over",
        false,
        c.pattern().island(&cut("ACT_T", s)),
    );
    c.write(
        "gcut",
        "GCUT.8.over",
        true,
        c.pattern()
            .island(&cut("ACT_T", -5.0))
            .island(&cut("ACT_B", -5.0)),
    );

    // GCUT.7: the cut's end on a live gate's edge. Under a DUMMY the gate is not live.
    let cut_at: Shape<'static> = ("GCUT", 14.0, 0.0, 14.0 + len, h);
    let gate: Shape<'static> = ("GATE", 14.0, -30.0, 28.0, 40.0);
    let dummy: Shape<'static> = ("DUMMY", 14.0, -30.0, 28.0, 40.0);
    c.write(
        "gcut",
        "GCUT.7.edge",
        false,
        c.pattern()
            .island(&[cut_at, gate, dummy])
            .island(&cut("ACT_T", s)),
    );
    c.write(
        "gcut",
        "GCUT.7.edge",
        true,
        c.pattern().island(&[cut_at, gate]),
    );
}

/// The sheets of each tier: against the rail, and where a sheet may end.
fn act(c: &Corpus<'_>) {
    for (tier, own) in [("ACT_T", "DUMMY_T"), ("ACT_B", "DUMMY_B")] {
        let s = c.src(&format!("{tier}.BPR.1"), "min_space", 10.0);
        let len = c.src(&format!("{tier}.2"), "min_width", 84.0);
        // A sheet between two diffusion breaks, `gap` above a 32 nm rail.
        let sheet = |gap: f64| -> [Shape<'static>; 4] {
            let y = 32.0 + gap;
            [
                ("BPR", -20.0, 0.0, len + 20.0, 32.0),
                (tier, 0.0, y, len, y + 20.0),
                ("DUMMY", -7.0, y, 7.0, y + 20.0),
                ("DUMMY", len - 7.0, y, len + 7.0, y + 20.0),
            ]
        };
        let name = format!("{tier}.BPR.1.space");
        c.write("act", &name, false, c.pattern().island(&sheet(s)));
        c.write(
            "act",
            &name,
            true,
            c.pattern().island(&sheet(s - DBU)).island(&sheet(0.0)),
        );

        // .6: an end must touch DUMMY or the tier's own break. As cfet.lydrc words it,
        // a break that meets only part of the end is enough; a bare end is not.
        let ending = |left: Option<Shape<'static>>, right: Option<Shape<'static>>| {
            let mut v: Vec<Shape<'static>> = vec![(tier, 0.0, 0.0, len, 20.0)];
            v.extend(left);
            v.extend(right);
            v
        };
        let whole = ("DUMMY", -7.0, -10.0, 7.0, 30.0);
        let part = (own, len - 7.0, 10.0, len + 7.0, 40.0);
        let name = format!("{tier}.6.end");
        c.write(
            "act",
            &name,
            false,
            c.pattern().island(&ending(Some(whole), Some(part))),
        );
        c.write(
            "act",
            &name,
            true,
            c.pattern()
                .island(&ending(Some(whole), None))
                .island(&ending(None, None)),
        );
    }
}

/// The contacts of each tier: beside a gate, and the rail contacts .2 exempts.
fn sdcon(c: &Corpus<'_>) {
    for (con, rail_via) in [("SDCON", "VBPRT"), ("SDCON_B", "VBPR")] {
        let w = c.src(&format!("{con}.1"), "exact_width", 16.0);
        let s = c.src(&format!("{con}.2"), "min_space", 20.0);
        let g = c.src(&format!("{con}.GATE.1"), "min_space", 6.0);

        // .GATE.1: the horizontal space, and the contact that abuts a gate.
        let beside = |gap: f64| -> [Shape<'static>; 2] {
            [
                (con, 0.0, 0.0, w, 40.0),
                ("GATE", w + gap, -10.0, w + gap + 14.0, 50.0),
            ]
        };
        let name = format!("{con}.GATE.1.space");
        c.write("sdcon", &name, false, c.pattern().island(&beside(g)));
        c.write(
            "sdcon",
            &name,
            true,
            c.pattern().island(&beside(g - DBU)).island(&beside(0.0)),
        );

        // .2: two contacts, one above the other. A rail via on a contact makes it a
        // rail contact; two of those answer to no spacing, a signal contact to both.
        let stack = |gap: f64, lower: bool, upper: bool| -> Vec<Shape<'static>> {
            let y = 40.0 + gap;
            let mut v: Vec<Shape<'static>> =
                vec![(con, 0.0, 0.0, w, 40.0), (con, 0.0, y, w, y + 40.0)];
            if lower {
                v.push((rail_via, 0.0, 5.0, 16.0, 16.0));
            }
            if upper {
                v.push((rail_via, 0.0, y + 5.0, 16.0, y + 16.0));
            }
            v
        };
        let name = format!("{con}.2.rail");
        c.write(
            "sdcon",
            &name,
            false,
            c.pattern()
                .island(&stack(s, false, false))
                .island(&stack(s, true, false))
                .island(&stack(10.0, true, true)),
        );
        c.write(
            "sdcon",
            &name,
            true,
            c.pattern()
                .island(&stack(s - DBU, false, false))
                .island(&stack(s - DBU, true, false))
                .island(&stack(s - DBU, false, true)),
        );
    }
}

/// A via against a 40 nm square of `other`: beside it, above it and corner to corner,
/// each `gap` away (the corner `(dx, dy)` away), then abutting and overlapping it.
struct Against {
    via: Shape<'static>,
    other: &'static str,
}

impl Against {
    fn beside(&self, gap: f64) -> [Shape<'static>; 2] {
        let (_, _, _, x1, _) = self.via;
        [
            self.via,
            (self.other, x1 + gap, -14.0, x1 + gap + 40.0, 26.0),
        ]
    }

    fn above(&self, gap: f64) -> [Shape<'static>; 2] {
        let (_, _, _, _, y1) = self.via;
        [
            self.via,
            (self.other, -13.0, y1 + gap, 27.0, y1 + gap + 40.0),
        ]
    }

    fn corner(&self, dx: f64, dy: f64) -> [Shape<'static>; 2] {
        let (_, _, _, x1, y1) = self.via;
        [
            self.via,
            (self.other, x1 + dx, y1 + dy, x1 + dx + 40.0, y1 + dy + 40.0),
        ]
    }

    fn over(&self) -> [Shape<'static>; 2] {
        [self.via, (self.other, -13.0, -14.0, 27.0, 26.0)]
    }
}

/// The run of a corner pair for a spacing `s`: about `s`/√2 across, on the grid.
fn corner_run(s: f64) -> f64 {
    (s * 0.7 / DBU).round() * DBU
}

/// The vias that pass a tier. VSDB rises from the bottom contact beside the top tier,
/// VBPRT drops from the top contact beside the bottom one; each keeps off the sheet and
/// the contact it passes, every way. Abutting is closer than the spacing and so is
/// overlapping - but for VBPRT.7, to which cfet.lydrc gives no overlap companion.
fn deep_vias(c: &Corpus<'_>) {
    let vsdb = ("VSDB", 0.0, 0.0, 13.0, 12.0);
    let vbprt = ("VBPRT", 0.0, 0.0, 16.0, 11.0);
    for (deck, rule, via, other, value, over_is_bad) in [
        ("vsd", "VSDB.6", vsdb, "ACT_T", 6.0, true),
        ("vsd", "VSDB.7", vsdb, "SDCON", 4.0, true),
        ("vbpr", "VBPRT.6", vbprt, "SDCON_B", 5.0, true),
        ("vbpr", "VBPRT.7", vbprt, "ACT_B", 10.0, false),
    ] {
        let s = c.src(rule, "min_space", value);
        let a = Against { via, other };
        let dx = corner_run(s);
        let dy = corner_rise(s, dx);
        let name = format!("{rule}.space");
        let mut good = c
            .pattern()
            .island(&a.beside(s))
            .island(&a.above(s))
            .island(&a.corner(dx, dy));
        let mut bad = c
            .pattern()
            .island(&a.beside(s - DBU))
            .island(&a.above(s - DBU))
            .island(&a.corner(dx, dy - DBU))
            .island(&a.beside(0.0))
            .island(&a.above(0.0));
        if over_is_bad {
            bad = bad.island(&a.over());
        } else {
            good = good.island(&a.over());
        }
        c.write(deck, &name, false, good);
        c.write(deck, &name, true, bad);
    }
}

/// VBPR.5: a rail via lands on the rail.
fn vbpr(c: &Corpus<'_>) {
    let h = c.src("VBPR.1", "exact_width", 11.0);
    let w = c.src("VBPR.2", "exact_width", 16.0);
    let via = |y: f64| -> [Shape<'static>; 3] {
        [
            ("BPR", -20.0, -16.0, 40.0, 16.0),
            ("SDCON_B", 0.0, 0.0, w, 60.0),
            ("VBPR", 0.0, y, w, y + h),
        ]
    };
    c.write("vbpr", "VBPR.5.rail", false, c.pattern().island(&via(0.0)));
    c.write("vbpr", "VBPR.5.rail", true, c.pattern().island(&via(40.0)));
}

/// VG.ACT.1: a gate contact keeps 6 nm from a sheet across y and corner to corner, and
/// off it. Beside a sheet it answers to nothing: the rule reads horizontal edges.
fn vg(c: &Corpus<'_>) {
    let s = c.src("VG.ACT.1", "min_space", 6.0);
    let via = ("VG", 0.0, 0.0, 14.0, 12.0);
    let top = Against {
        via,
        other: "ACT_T",
    };
    let bottom = Against {
        via,
        other: "ACT_B",
    };
    let dx = corner_run(s);
    let dy = corner_rise(s, dx);
    c.write(
        "vg",
        "VG.ACT.1.space",
        false,
        c.pattern()
            .island(&top.above(s))
            .island(&bottom.above(s))
            .island(&top.corner(dx, dy))
            .island(&top.beside(DBU)),
    );
    c.write(
        "vg",
        "VG.ACT.1.space",
        true,
        c.pattern()
            .island(&top.above(s - DBU))
            .island(&bottom.above(s - DBU))
            .island(&top.corner(dx, dy - DBU))
            .island(&top.above(0.0))
            .island(&bottom.over()),
    );
}

/// The corner-to-corner spacings: two shapes that face each other nowhere. A pair
/// whose corners are exactly in line faces nowhere either and answers to the rule.
fn corners(c: &Corpus<'_>) {
    for (deck, layer, rule, value, w, h, dx) in [
        ("m0", "M0", "M0.5", 15.0, 40.0, 12.0, 9.0),
        ("v0", "V0", "V0.6", 18.0, 14.0, 12.0, 11.0),
        ("m1", "M1", "M1.5", 16.0, 14.0, 40.0, 10.0),
        ("v1", "V1", "V1.6", 18.0, 14.0, 12.0, 11.0),
        ("m2", "M2", "M2.5", 15.0, 40.0, 12.0, 9.0),
    ] {
        let s = c.src(rule, "min_space", value);
        let dy = corner_rise(s, dx);
        let pair = |dx: f64, dy: f64| -> [Shape<'static>; 2] {
            [
                (layer, 0.0, 0.0, w, h),
                (layer, w + dx, h + dy, 2.0 * w + dx, 2.0 * h + dy),
            ]
        };
        let name = format!("{rule}.corner");
        c.write(
            deck,
            &name,
            false,
            c.pattern().island(&pair(dx, dy)).island(&pair(0.0, s)),
        );
        c.write(
            deck,
            &name,
            true,
            c.pattern()
                .island(&pair(dx, dy - DBU))
                .island(&pair(0.0, s - DBU)),
        );
    }
}

/// M1.6, a bend, read on the merged layer. Two rectangles that abut into an L are a
/// bend, which cfet.lydrc, reading each drawn polygon, does not see; an L drawn in one
/// piece and squared off by a rectangle is not, which cfet.lydrc reports.
fn m1(c: &Corpus<'_>) {
    let w = c.src("M1.1", "min_width", 14.0);
    let len = c.src("M1.2", "min_width", 28.0);
    let l = [
        (0.0, 0.0),
        (2.0 * w, 0.0),
        (2.0 * w, len),
        (w, len),
        (w, 2.0 * len),
        (0.0, 2.0 * len),
    ];
    c.write(
        "m1",
        "M1.6.merged",
        false,
        c.pattern()
            .island(&[("M1", w, len, 2.0 * w, 2.0 * len)])
            .poly("M1", &l),
    );
    c.write(
        "m1",
        "M1.6.merged",
        true,
        c.pattern()
            .island(&[("M1", 0.0, 0.0, w, 2.0 * len), ("M1", w, 0.0, 2.0 * w, len)])
            .island(&[("M1", 200.0, 0.0, 200.0 + w, len)])
            .poly("M1", &l),
    );
}

/// V1's enclosures: 4 nm of M1 past the via's ends, 4 nm of M2 past its sides.
fn v1(c: &Corpus<'_>) {
    let e1 = c.src("V1.M1.EN", "min_enclosure", 4.0);
    let e2 = c.src("V1.M2.EN", "min_enclosure", 4.0);
    let via = |m1: f64, m2: f64| -> [Shape<'static>; 3] {
        [
            ("V1", 0.0, 0.0, 14.0, 12.0),
            ("M1", 0.0, -m1, 14.0, 40.0),
            ("M2", -m2, 0.0, 30.0, 12.0),
        ]
    };
    c.write(
        "v1",
        "V1.M1.EN.end",
        false,
        c.pattern().island(&via(e1, 10.0)),
    );
    c.write(
        "v1",
        "V1.M1.EN.end",
        true,
        c.pattern().island(&via(e1 - DBU, 10.0)),
    );
    c.write(
        "v1",
        "V1.M2.EN.side",
        false,
        c.pattern().island(&via(10.0, e2)),
    );
    c.write(
        "v1",
        "V1.M2.EN.side",
        true,
        c.pattern().island(&via(10.0, e2 - DBU)),
    );
}

/// M2.2, a wire's least length.
fn m2(c: &Corpus<'_>) {
    let h = c.src("M2.1", "min_width", 12.0);
    let len = c.src("M2.2", "min_width", 24.0);
    c.write(
        "m2",
        "M2.2.length",
        false,
        c.pattern().island(&[("M2", 0.0, 0.0, len, h)]),
    );
    c.write(
        "m2",
        "M2.2.length",
        true,
        c.pattern().island(&[("M2", 0.0, 0.0, len - DBU, h)]),
    );
}
