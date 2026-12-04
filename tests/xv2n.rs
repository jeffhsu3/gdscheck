// SPDX-FileCopyrightText: 2026 aesc silicon
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! XV2N ("cross-vendor 2 nm") end-to-end DRC tests.
//!
//! Exercises all five XV2N rule sections across profiles P0/P1/P2, overlay corners
//! opt/nom/pes, cell/block/chip levels, multi-patterning connectivity, and 7 µm / 20 µm
//! tile-size invariance:
//!   - Section B: relaxed-pitch layers (V11–RDL, BV2–BRDL) and XVTGT exemption
//!   - Section C: overlay-corner via EN / shifted OV / IN rules + P2 implant enclosures
//!   - Section D: chip-level in-die overlay target coverage (XV.TGT.1)
//!   - Section E: DUV/EUV multi-patterning colouring and odd-cycle detection
//!   - Section F: memory redundancy, MBIST/BISR wrapper, and eFuse scaling rules

use gds21::{GdsBoundary, GdsElement, GdsLibrary, GdsPoint, GdsStruct, GdsUnits};
use gdscheck::{RunOptions, run_drc_with_options};
use rstest::rstest;
use std::collections::BTreeMap;

// GDS layer numbers from pdks/xv2n/pdk.yml (coordinates below are in half-nm DBUs via nm*2).
const ACT: i16 = 2;
const GATE: i16 = 3;
const NSEL: i16 = 6;
const PSEL: i16 = 7;
const BPR: i16 = 8;
const VBPR: i16 = 9;
const SDCON: i16 = 10;
const VSD: i16 = 11;
const M0: i16 = 20;
const V0: i16 = 22;
const M1: i16 = 25;
const M11: i16 = 75;
const V11: i16 = 77;
const M12: i16 = 80;
const V12: i16 = 82;
const M13: i16 = 85;
const RDL: i16 = 90;
const SVT: i16 = 96;
const XVTGT: i16 = 300;
const MEMARRAY: i16 = 310;
const REDROW: i16 = 311;
const REDCOL: i16 = 312;
const MBIST: i16 = 313;
const EFUSE: i16 = 314;
const BV0: i16 = 910;
const BM1: i16 = 920;
const BM2: i16 = 940;
const BV2: i16 = 950;
const BM3: i16 = 960;
const BRDL: i16 = 1000;
/// Declared in the layer table and read by no deck.
const BOUNDARY: (i16, i16) = (235, 250);

/// Axis-aligned rectangle with coordinates in **half-nm** units (0.5 nm DBU).
fn rect_dbu(layer: i16, dt: i16, [x0, y0, x1, y1]: [i32; 4]) -> GdsElement {
    GdsElement::GdsBoundary(GdsBoundary {
        layer,
        datatype: dt,
        xy: [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
            .map(|(x, y)| GdsPoint::new(x, y))
            .to_vec(),
        ..Default::default()
    })
}

/// Axis-aligned rectangle with integer-nanometre coordinates (converted to 0.5 nm DBU).
fn rect_nm(layer: i16, dt: i16, [x0, y0, x1, y1]: [i32; 4]) -> GdsElement {
    rect_dbu(layer, dt, [x0 * 2, y0 * 2, x1 * 2, y1 * 2])
}

/// Axis-aligned rectangle with micron coordinates (converted to 0.5 nm DBU).
fn rect_um(layer: i16, dt: i16, [x0, y0, x1, y1]: [f64; 4]) -> GdsElement {
    let to_dbu = |v: f64| (v * 2000.0).round() as i32;
    rect_dbu(layer, dt, [to_dbu(x0), to_dbu(y0), to_dbu(x1), to_dbu(y1)])
}

fn poly_nm(layer: i16, dt: i16, pts: &[(i32, i32)]) -> GdsElement {
    let mut xy: Vec<GdsPoint> = pts
        .iter()
        .map(|&(x, y)| GdsPoint::new(x * 2, y * 2))
        .collect();
    xy.push(xy[0].clone());
    GdsElement::GdsBoundary(GdsBoundary {
        layer,
        datatype: dt,
        xy,
        ..Default::default()
    })
}

fn library(elems: Vec<GdsElement>) -> GdsLibrary {
    let mut top = GdsStruct::new("TOP");
    top.elems = elems;
    let mut lib = GdsLibrary::new("XV2N_TEST");
    lib.units = GdsUnits(0.0005, 0.5e-9);
    lib.structs = vec![top];
    lib
}

fn run_suite(lib: &GdsLibrary, suite: &str, tile_um: f64) -> BTreeMap<String, usize> {
    let vs = run_drc_with_options(
        lib,
        "xv2n",
        &[],
        Some(suite),
        "TOP",
        true,
        &RunOptions {
            tile_um,
            ..Default::default()
        },
    )
    .expect("xv2n DRC run failed");
    let mut counts = BTreeMap::new();
    for v in vs {
        *counts.entry(v.rule_id).or_default() += 1;
    }
    counts
}

fn run_decks(lib: &GdsLibrary, decks: &[&str], tile_um: f64) -> BTreeMap<String, usize> {
    let vs = run_drc_with_options(
        lib,
        "xv2n",
        decks,
        None,
        "TOP",
        true,
        &RunOptions {
            tile_um,
            ..Default::default()
        },
    )
    .expect("xv2n deck run failed");
    let mut counts = BTreeMap::new();
    for v in vs {
        *counts.entry(v.rule_id).or_default() += 1;
    }
    counts
}

fn hit(counts: &BTreeMap<String, usize>, rule: &str) -> usize {
    counts.get(rule).copied().unwrap_or(0)
}

// ===========================================================================
// Section B: Relaxed-pitch layers & XVTGT metrology exemption
// ===========================================================================

#[test]
fn section_b_relaxed_layers_and_xvtgt_exemption() {
    // Failing shapes on V11, M12, RDL, BV2, BM3, BRDL.
    let bad = vec![
        // V11.W.1 (exact 56 nm in x): drawn 60 nm wide, 300 nm tall
        rect_nm(V11, 0, [0, 0, 60, 300]),
        // V11.G.1 (non-rectangle bent V11)
        poly_nm(
            V11,
            0,
            &[
                (500, 0),
                (556, 0),
                (556, 200),
                (620, 200),
                (620, 300),
                (500, 300),
            ],
        ),
        // M12.W.1 (< 360 nm) and M12.A.1 (< 0.2592 um^2)
        rect_nm(M12, 0, [2000, 0, 2300, 500]),
        // M12.S.2 corner-to-corner < 450 nm (diagonal offset 300 x 300 -> 424 nm < 450 nm)
        rect_nm(M12, 0, [4000, 0, 5000, 1000]),
        rect_nm(M12, 0, [5300, 1300, 6300, 2300]),
        // RDL.W.1 (< 1600 nm)
        rect_nm(RDL, 0, [8000, 0, 9000, 3000]),
        // BV2.W.2 (exact 56 nm in y): drawn 300 x 60 nm
        rect_nm(BV2, 0, [0, 4000, 300, 4060]),
        // BM3.A.1 (360 x 500 nm = 0.18 um^2 < 0.2592 um^2)
        rect_nm(BM3, 0, [2000, 4000, 2360, 4500]),
        // BRDL.W.1 (< 1600 nm)
        rect_nm(BRDL, 0, [8000, 4000, 9200, 7000]),
    ];
    let counts = run_decks(
        &library(bad.clone()),
        &["relaxed_beol", "relaxed_backside"],
        20.0,
    );
    assert!(hit(&counts, "V11.W.1") > 0);
    assert!(hit(&counts, "V11.G.1") > 0);
    assert!(hit(&counts, "M12.W.1") > 0);
    assert!(hit(&counts, "M12.A.1") > 0);
    assert!(hit(&counts, "M12.S.2") > 0);
    assert_eq!(
        hit(&counts, "M12.S.1"),
        0,
        "corner-to-corner must not trip M12.S.1"
    );
    assert!(hit(&counts, "RDL.W.1") > 0);
    assert!(hit(&counts, "BV2.W.2") > 0);
    assert!(hit(&counts, "BM3.A.1") > 0);
    assert!(hit(&counts, "BRDL.W.1") > 0);

    // Wrapping the same metrology shapes inside XVTGT (300/0) exempts all of them.
    let mut wrapped = bad;
    wrapped.push(rect_nm(XVTGT, 0, [-1000, -1000, 11000, 9000]));
    let exempt = run_decks(
        &library(wrapped),
        &["relaxed_beol", "relaxed_backside", "xv_vias_p1_nom"],
        20.0,
    );
    assert!(
        exempt.is_empty(),
        "XVTGT must exempt Section B/C metrology, got {exempt:?}"
    );
}

// ===========================================================================
// Section C: Overlay-corner via EN / shifted OV / IN + P2 implant enclosures
// ===========================================================================

/// V11 (56 x 300 nm) landing between vertical M11 (56 x 1000 nm) and horizontal M12.
/// `enc_x_dbu` is M12's enclosure of V11 along x (in 0.5 nm DBU).
fn v11_m12_en_fixture(enc_x_dbu: i32) -> GdsLibrary {
    // V11 at x=[2000, 2112] (56 nm), y=[2000, 2600] (300 nm)
    // M11 vertical: x=[2000, 2112], y=[1000, 3600] (encloses V11 in y by 500 nm)
    // M12 horizontal: x=[2000 - enc, 2112 + enc] (extended on right for M12.A.1), y=[1900, 2700] (400 nm)
    let elems = vec![
        rect_dbu(M11, 0, [2000, 1000, 2112, 3600]),
        rect_dbu(V11, 0, [2000, 2000, 2112, 2600]),
        rect_dbu(M12, 0, [2000 - enc_x_dbu, 1900, 5000, 2700]),
    ];
    library(elems)
}

#[rstest]
#[case::en_12nm(24, [0, 0, 1, 1])] // 12.0 nm: passes P0 & P1 opt, fails P1 nom (14.5) & pes (19)
#[case::en_14_5nm(29, [0, 0, 0, 1])] // 14.5 nm: passes P0, P1 opt, P1 nom; fails P1 pes (19)
#[case::en_19nm(38, [0, 0, 0, 0])] // 19.0 nm: passes all corners
fn section_c_v11_m12_enclosure_scales_with_corner(
    #[case] enc_dbu: i32,
    #[case] expected: [usize; 4],
) {
    let lib = v11_m12_en_fixture(enc_dbu);
    let decks = [
        "xv_vias_p0",
        "xv_vias_p1_opt",
        "xv_vias_p1_nom",
        "xv_vias_p1_pes",
    ];
    for (deck, exp) in decks.iter().zip(expected) {
        let counts = run_decks(&lib, &[deck], 20.0);
        assert_eq!(
            hit(&counts, "V11.M12.EN.1"),
            exp,
            "enc_dbu={enc_dbu} on {deck}: {counts:?}"
        );
    }
}

/// V11 flush with top edge of M12 so shifting M12 down by `-shift` cuts its landed y-span
/// to `cut_h_nm - shift_nm` (must remain >= 300 nm). Placed at `origin_nm` to test tile lines.
fn v11_m12_ov_fixture(origin_nm: i32, cut_h_dbu: i32) -> GdsLibrary {
    let ox = origin_nm * 2;
    let oy = origin_nm * 2;
    // M12 height 400 nm (800 DBU): y = [oy, oy + 800]
    // V11 top flush with oy + 800: y = [oy + 800 - cut_h_dbu, oy + 800]
    let elems = vec![
        rect_dbu(M11, 0, [ox, oy - 200, ox + 112, oy + 1000]),
        rect_dbu(V11, 0, [ox, oy + 800 - cut_h_dbu, ox + 112, oy + 800]),
        rect_dbu(M12, 0, [ox - 200, oy, ox + 2000, oy + 800]),
    ];
    library(elems)
}

#[test]
fn section_c_v11_m12_shifted_overlap_and_tile_invariance() {
    // cut_h = 310 nm (620 DBU):
    //   P1 opt (shift 8.0 nm): 302.0 >= 300 -> pass
    //   P0     (shift 9.0 nm): 301.0 >= 300 -> pass
    //   P1 nom (shift 11.5 nm): 298.5 < 300 -> fail
    //   P1 pes (shift 16.0 nm): 294.0 < 300 -> fail
    for (origin_nm, tile_um) in [(1000, 20.0), (6950, 7.0), (6950, 20.0)] {
        let lib = v11_m12_ov_fixture(origin_nm, 620);
        assert_eq!(
            hit(
                &run_decks(&lib, &["xv_vias_p1_opt"], tile_um),
                "V11.M12.OV.1"
            ),
            0
        );
        assert_eq!(
            hit(&run_decks(&lib, &["xv_vias_p0"], tile_um), "V11.M12.OV.1"),
            0
        );
        assert_eq!(
            hit(
                &run_decks(&lib, &["xv_vias_p1_nom"], tile_um),
                "V11.M12.OV.1"
            ),
            2
        );
        assert_eq!(
            hit(
                &run_decks(&lib, &["xv_vias_p1_pes"], tile_um),
                "V11.M12.OV.1"
            ),
            2
        );
    }

    // cut_h = 311.5 nm (623 DBU): passes P1 nom (311.5 - 11.5 = 300.0), fails P1 pes (295.5).
    let lib = v11_m12_ov_fixture(1000, 623);
    assert_eq!(
        hit(&run_decks(&lib, &["xv_vias_p1_nom"], 20.0), "V11.M12.OV.1"),
        0
    );
    assert_eq!(
        hit(&run_decks(&lib, &["xv_vias_p1_pes"], 20.0), "V11.M12.OV.1"),
        2
    );

    // Protruding V11 outside M12 triggers V11.M12.IN.1.
    let protruding = library(vec![
        rect_nm(M11, 0, [1000, 800, 1056, 1500]),
        rect_nm(V11, 0, [1000, 1000, 1056, 1300]),
        rect_nm(M12, 0, [1010, 900, 2000, 1400]),
    ]);
    assert!(
        hit(
            &run_decks(&protruding, &["xv_vias_p1_nom"], 20.0),
            "V11.M12.IN.1"
        ) > 0
    );
}

#[test]
fn section_c_backside_bv2_bm3_and_same_vendor_v12_m12() {
    // Backside cross-vendor BV2 (310 nm wide in x, 56 nm tall in y) flush to right of BM3.
    // BM3 encloses BV2 in y by 12 nm (24 DBU): passes P0/P1 opt, fails P1 nom (14.5) & pes (19).
    // Shifted overlap in x: 310 - shift (P1 opt 8.5 -> 301.5 ok, P0 9.5 -> 300.5 ok,
    // P1 nom 12.0 -> 298.0 fail, P1 pes 16.5 -> 293.5 fail).
    let bv2_lib = library(vec![
        rect_dbu(BM2, 0, [1800, 2000, 3200, 2112]),
        rect_dbu(BV2, 0, [2180, 2000, 2800, 2112]), // 310 nm x 56 nm
        rect_dbu(BM3, 0, [2000, 1976, 2800, 4000]), // y-enclosure at bottom = 12 nm; right flush
    ]);
    assert_eq!(
        hit(&run_decks(&bv2_lib, &["xv_vias_p0"], 20.0), "BV2.BM3.EN.1"),
        0
    );
    assert_eq!(
        hit(&run_decks(&bv2_lib, &["xv_vias_p0"], 20.0), "BV2.BM3.OV.1"),
        0
    );
    assert_eq!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_opt"], 20.0),
            "BV2.BM3.EN.1"
        ),
        0
    );
    assert_eq!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_opt"], 20.0),
            "BV2.BM3.OV.1"
        ),
        0
    );
    assert!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_nom"], 20.0),
            "BV2.BM3.EN.1"
        ) > 0
    );
    assert!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_nom"], 20.0),
            "BV2.BM3.OV.1"
        ) > 0
    );
    assert!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_pes"], 20.0),
            "BV2.BM3.EN.1"
        ) > 0
    );
    assert!(
        hit(
            &run_decks(&bv2_lib, &["xv_vias_p1_pes"], 20.0),
            "BV2.BM3.OV.1"
        ) > 0
    );

    // Same-vendor Canon KrF V12 on M12: 20 nm enclosure passes P0/P1 opt/P1 nom, fails P1 pes (20.5).
    let v12_lib = library(vec![
        rect_nm(M12, 0, [1000, 1000, 2000, 1400]),
        rect_nm(V12, 0, [1020, 1050, 1320, 1350]),
        rect_nm(M13, 0, [1000, 900, 1400, 2000]),
    ]);
    assert_eq!(
        hit(&run_decks(&v12_lib, &["xv_vias_p0"], 20.0), "V12.M12.EN.1"),
        0
    );
    assert_eq!(
        hit(
            &run_decks(&v12_lib, &["xv_vias_p1_nom"], 20.0),
            "V12.M12.EN.1"
        ),
        0
    );
    assert!(
        hit(
            &run_decks(&v12_lib, &["xv_vias_p1_pes"], 20.0),
            "V12.M12.EN.1"
        ) > 0
    );
}

#[test]
fn profile_p2_implant_enclosures_and_cell_level_exclusions() {
    // ACT 100 x 13 nm inside NSEL/SVT with 16.5 nm (33 DBU) y-enclosure (like GT2N w31 cells)
    // and narrow 42 nm width to confirm cell suites skip ACT.2 / NSEL.2 while block enforces them.
    let w31_like = library(vec![
        rect_dbu(ACT, 0, [0, 33, 84, 59]),
        rect_dbu(NSEL, 0, [0, 0, 84, 144]),
        rect_dbu(SVT, 0, [0, 0, 84, 144]),
    ]);
    // Cell level: P0 & P1 (15 nm) pass NSEL.3/SVT.3 and skip ACT.2/NSEL.2.
    let c_p0 = run_suite(&w31_like, "cell_p0", 20.0);
    assert_eq!(hit(&c_p0, "NSEL.3"), 0);
    assert_eq!(hit(&c_p0, "SVT.3"), 0);
    assert_eq!(hit(&c_p0, "ACT.2"), 0);
    assert_eq!(hit(&c_p0, "NSEL.2"), 0);
    // Block level enforces ACT.2 and NSEL.2.
    let blk = run_suite(&w31_like, "main", 20.0);
    assert!(hit(&blk, "ACT.2") > 0);
    assert!(hit(&blk, "NSEL.2") > 0);
    // P2 opt (20 nm) / nom (23.5 nm) / pes (28.5 nm) all reject 16.5 nm enclosure.
    for suite in ["cell_p2_opt", "cell_p2_nom", "cell_p2_pes"] {
        let c = run_suite(&w31_like, suite, 20.0);
        assert!(hit(&c, "NSEL.3") > 0, "{suite} must flag NSEL.3 at 16.5 nm");
        assert!(hit(&c, "SVT.3") > 0, "{suite} must flag SVT.3 at 16.5 nm");
    }

    // 25.5 nm (51 DBU) y-enclosure (like GT2N w13 cells): passes P2 opt (20) & nom (23.5), fails P2 pes (28.5).
    let w13_like = library(vec![
        rect_dbu(ACT, 0, [0, 51, 200, 77]),
        rect_dbu(PSEL, 0, [0, 0, 200, 144]),
        rect_dbu(SVT, 0, [0, 0, 200, 144]),
    ]);
    assert_eq!(hit(&run_suite(&w13_like, "cell_p2_opt", 20.0), "PSEL.3"), 0);
    assert_eq!(hit(&run_suite(&w13_like, "cell_p2_nom", 20.0), "PSEL.3"), 0);
    assert_eq!(hit(&run_suite(&w13_like, "cell_p2_nom", 20.0), "SVT.3"), 0);
    assert!(hit(&run_suite(&w13_like, "cell_p2_pes", 20.0), "PSEL.3") > 0);
    assert!(hit(&run_suite(&w13_like, "cell_p2_pes", 20.0), "SVT.3") > 0);
}

// ===========================================================================
// Section D: Chip-level in-die overlay target coverage (XV.TGT.1)
// ===========================================================================

fn target_die(targets: &[(f64, f64, bool)]) -> GdsLibrary {
    // 8000 x 12000 um die frame via corner RDL pads (valid 10 x 10 um pads).
    let mut elems = vec![
        rect_um(RDL, 0, [0.0, 0.0, 10.0, 10.0]),
        rect_um(RDL, 0, [7990.0, 11990.0, 8000.0, 12000.0]),
    ];
    for &(cx, cy, with_v11) in targets {
        // 20 x 20 um XVTGT containing M12, BM3, BV2, and optionally V11.
        elems.push(rect_um(
            XVTGT,
            0,
            [cx - 10.0, cy - 10.0, cx + 10.0, cy + 10.0],
        ));
        elems.push(rect_um(M12, 0, [cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0]));
        if with_v11 {
            elems.push(rect_um(V11, 0, [cx - 2.0, cy - 2.0, cx + 2.0, cy + 2.0]));
        }
        elems.push(rect_um(BM3, 0, [cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0]));
        elems.push(rect_um(BV2, 0, [cx - 2.0, cy - 2.0, cx + 2.0, cy + 2.0]));
    }
    library(elems)
}

#[test]
fn target_must_contain_each_layers_geometry() {
    for (left, valid) in [(100, false), (90, false), (80, true)] {
        let layout = library(vec![
            rect_nm(XVTGT, 0, [0, 0, 100, 100]),
            rect_nm(M12, 0, [10, 10, 20, 20]),
            rect_nm(V11, 0, [left, 20, left + 20, 40]),
            rect_nm(BM3, 0, [left, 40, left + 20, 60]),
            rect_nm(BV2, 0, [60, 60, 80, 80]),
        ]);
        let counts = run_decks(&layout, &["xv_targets"], 20.0);
        for id in ["XV.TGT.1.M12_V11", "XV.TGT.1.BM3_BV2"] {
            assert_eq!(hit(&counts, id) == 0, valid, "{left} nm: {counts:?}");
        }
    }
}

#[test]
fn section_d_chip_overlay_target_coverage() {
    // Four targets at (2000, 3000), (6000, 3000), (2000, 9000), (6000, 9000) cover the
    // 8000 x 12000 um die within dx=3250 um, dy=5500 um.
    let full = target_die(&[
        (2000.0, 3000.0, true),
        (6000.0, 3000.0, true),
        (2000.0, 9000.0, true),
        (6000.0, 9000.0, true),
    ]);
    let c = run_decks(&full, &["xv_targets"], 20.0);
    assert!(c.is_empty(), "4-target grid must pass XV.TGT.1, got {c:?}");

    // Drop one target -> uncovered corner fails both edges.
    let three = target_die(&[
        (2000.0, 3000.0, true),
        (6000.0, 3000.0, true),
        (2000.0, 9000.0, true),
    ]);
    let c3 = run_decks(&three, &["xv_targets"], 20.0);
    assert!(hit(&c3, "XV.TGT.1.M12_V11") > 0);
    assert!(hit(&c3, "XV.TGT.1.BM3_BV2") > 0);
    // Block-level `main` suite does not run XV.TGT.1.
    let blk = run_suite(&three, "main", 20.0);
    assert_eq!(hit(&blk, "XV.TGT.1.M12_V11"), 0);
    assert_eq!(hit(&blk, "XV.TGT.1.BM3_BV2"), 0);

    // Target missing V11 fails M12_V11 only, leaving BM3_BV2 clean.
    let missing_v11 = target_die(&[
        (2000.0, 3000.0, true),
        (6000.0, 3000.0, true),
        (2000.0, 9000.0, true),
        (6000.0, 9000.0, false),
    ]);
    let cm = run_decks(&missing_v11, &["xv_targets"], 20.0);
    assert!(hit(&cm, "XV.TGT.1.M12_V11") > 0);
    assert_eq!(hit(&cm, "XV.TGT.1.BM3_BV2"), 0);
}

// ===========================================================================
// Section E: DUV/EUV multi-patterning colouring & connectivity
// ===========================================================================

#[test]
fn section_e_euv_m0_lele_rules_and_odd_cycles() {
    // Alternating c1/c2 tracks at 12 nm spacing: clean in both `mpt` and `mpt_colored`.
    let alt = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [0, 24, 100, 36]),
        rect_nm(M0, 1, [0, 48, 100, 60]),
    ]);
    assert!(run_suite(&alt, "mpt", 20.0).is_empty());
    assert!(run_suite(&alt, "mpt_colored", 20.0).is_empty());

    // Same-colour violation (M0.MP.SC.1): two c1 tracks 12 nm apart (< 14 nm).
    let sc_bad = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 1, [0, 24, 100, 36]),
    ]);
    assert!(hit(&run_suite(&sc_bad, "mpt", 20.0), "M0.MP.SC.1") > 0);
    let sc_ok = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 1, [0, 26, 100, 38]),
    ]);
    assert_eq!(hit(&run_suite(&sc_ok, "mpt", 20.0), "M0.MP.SC.1"), 0);

    // Different-colour violation (M0.MP.DC.1): c1 and c2 tracks 10 nm apart (< 12 nm).
    let dc_bad = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [0, 22, 100, 34]),
    ]);
    assert!(hit(&run_suite(&dc_bad, "mpt", 20.0), "M0.MP.DC.1") > 0);

    // Stitch overlap (M0.MP.ST.1): valid 16x12 passes; short 12x12, narrow 16x8, kissing 0x12 fail.
    let st_ok = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [84, 0, 184, 12]),
    ]);
    assert!(run_suite(&st_ok, "mpt", 20.0).is_empty());

    let st_short = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [88, 0, 188, 12]), // 12 nm < 16 nm
    ]);
    assert!(hit(&run_suite(&st_short, "mpt", 20.0), "M0.MP.ST.1") > 0);

    let st_narrow = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [80, 4, 180, 16]), // 20 nm x 8 nm (< 12 nm across)
    ]);
    assert!(hit(&run_suite(&st_narrow, "mpt", 20.0), "M0.MP.ST.1") > 0);

    let st_kiss = library(vec![
        rect_nm(M0, 1, [0, 0, 100, 12]),
        rect_nm(M0, 2, [100, 0, 200, 12]), // zero-overlap kissing edge
    ]);
    assert!(hit(&run_suite(&st_kiss, "mpt", 20.0), "M0.MP.ST.1") > 0);

    // Mixing uncoloured (dt 0) and coloured (dt 1) within 14 nm fails M0.MP.MIX.1.
    let mix_bad = library(vec![
        rect_nm(M0, 0, [0, 0, 100, 12]),
        rect_nm(M0, 1, [0, 24, 100, 36]), // 12 nm < 14 nm
    ]);
    assert!(hit(&run_suite(&mix_bad, "mpt", 20.0), "M0.MP.MIX.1") > 0);
    let mix_ok = library(vec![
        rect_nm(M0, 0, [0, 0, 100, 12]),
        rect_nm(M0, 1, [0, 26, 100, 38]), // 14 nm >= 14 nm
    ]);
    assert_eq!(hit(&run_suite(&mix_ok, "mpt", 20.0), "M0.MP.MIX.1"), 0);

    // Strict pre-colouring (M0.MP.COL.1) and invalid mask datatype (M0.MP.COL.2).
    let raw_only = library(vec![rect_nm(M0, 0, [0, 0, 100, 12])]);
    assert_eq!(hit(&run_suite(&raw_only, "mpt", 20.0), "M0.MP.COL.1"), 0);
    assert_eq!(
        hit(&run_suite(&raw_only, "mpt_colored", 20.0), "M0.MP.COL.1"),
        1
    );

    let bad_dt = library(vec![rect_nm(M0, 3, [0, 0, 100, 12])]);
    assert_eq!(hit(&run_suite(&bad_dt, "mpt", 20.0), "M0.MP.COL.2"), 1);
    let bad_dt_tgt = library(vec![
        rect_nm(M0, 3, [0, 0, 100, 12]),
        rect_nm(XVTGT, 0, [-10, -10, 110, 22]),
    ]);
    assert_eq!(hit(&run_suite(&bad_dt_tgt, "mpt", 20.0), "M0.MP.COL.2"), 0);

    // Uncoloured 3-track ladder (bipartite) passes M0.MP.ODD.1.
    let ladder = library(vec![
        rect_nm(M0, 0, [0, 0, 100, 12]),
        rect_nm(M0, 0, [0, 24, 100, 36]),
        rect_nm(M0, 0, [0, 48, 100, 60]),
    ]);
    assert_eq!(hit(&run_suite(&ladder, "mpt", 20.0), "M0.MP.ODD.1"), 0);

    // Uncoloured 3-cycle (triangle of shapes mutually < 14 nm apart) fails M0.MP.ODD.1
    // with 3 markers, identically across 7 um and 20 um tiles when straddling x = 7 um.
    for (ox, tile_um) in [(0, 20.0), (6960, 7.0), (6960, 20.0)] {
        let tri = library(vec![
            rect_nm(M0, 0, [ox, 0, ox + 30, 12]),
            rect_nm(M0, 0, [ox + 42, 0, ox + 72, 12]), // 12 nm right of #0
            rect_nm(M0, 0, [ox + 20, 24, ox + 52, 36]), // 12 nm above both #0 and #1
        ]);
        assert_eq!(
            hit(&run_suite(&tri, "mpt", tile_um), "M0.MP.ODD.1"),
            3,
            "3-cycle at ox={ox}, tile_um={tile_um}"
        );
    }
}

#[test]
fn uncoloured_pairs_must_admit_at_least_one_mask_assignment() {
    for (layer, id, limit) in [(M0, "M0.MP.DC.1", 24), (BV0, "BV0.MP.DC.1", 64)] {
        // Half-nm units: test one grid step below and exactly at the spacing floor.
        for gap in [limit - 1, limit] {
            let layout = library(vec![
                rect_dbu(layer, 0, [0, 0, 80, 24]),
                rect_dbu(layer, 0, [0, 24 + gap, 80, 48 + gap]),
            ]);
            let counts = run_decks(&layout, &["mpt"], 20.0);
            assert_eq!(hit(&counts, id) > 0, gap < limit, "{gap} DBU: {counts:?}");
        }
    }
}

#[test]
fn section_e_duv_bv0_arfi_lele_and_five_cycle() {
    // BV0 (ArFi LELE): s_same = 44 nm, s_diff = 32 nm, no overlap (cut).
    let ok = library(vec![
        rect_nm(BV0, 1, [0, 0, 40, 32]),
        rect_nm(BV0, 2, [72, 0, 112, 32]), // 32 nm gap
    ]);
    assert!(run_suite(&ok, "mpt_colored", 20.0).is_empty());

    let sc_bad = library(vec![
        rect_nm(BV0, 1, [0, 0, 40, 32]),
        rect_nm(BV0, 1, [80, 0, 120, 32]), // 40 nm < 44 nm
    ]);
    assert!(hit(&run_suite(&sc_bad, "mpt", 20.0), "BV0.MP.SC.1") > 0);

    let dc_bad = library(vec![
        rect_nm(BV0, 1, [0, 0, 40, 32]),
        rect_nm(BV0, 2, [70, 0, 110, 32]), // 30 nm < 32 nm
    ]);
    assert!(hit(&run_suite(&dc_bad, "mpt", 20.0), "BV0.MP.DC.1") > 0);

    let ov_bad = library(vec![
        rect_nm(BV0, 1, [0, 0, 40, 32]),
        rect_nm(BV0, 2, [30, 0, 70, 32]),
    ]);
    assert!(hit(&run_suite(&ov_bad, "mpt", 20.0), "BV0.MP.OV.1") > 0);

    // 5-cycle on uncoloured BV0: ring of 5 cuts each 36 nm (< 44 nm) from its two neighbours
    // and >= 60 nm from non-neighbours.
    let c5 = library(vec![
        rect_nm(BV0, 0, [0, 0, 40, 32]),      // #0
        rect_nm(BV0, 0, [76, 0, 116, 32]),    // #1 (36 nm from #0)
        rect_nm(BV0, 0, [140, 68, 180, 100]), // #2 (dx=24, dy=36 -> 43.27 < 44 from #1)
        rect_nm(BV0, 0, [48, 128, 88, 160]),  // #3 (dx=52? wait: let's place #2..#4 cleanly)
        rect_nm(BV0, 0, [-30, 68, 10, 100]),  // #4
    ]);
    // Verify pairwise distances explicitly for a clean 5-cycle:
    //   #0: [0..40, 0..32]
    //   #1: [76..116, 0..32]       d(0,1) = 36 < 44
    //   #2: [100..140, 68..100]    d(1,2) = 36 < 44, d(0,2) = hypot(60, 36) = 70 >= 44
    //   #3: [38..78, 136..168]     d(2,3) = hypot(22, 36) = 42.2 < 44
    //   #4: [-24..16, 68..100]     d(3,4) = hypot(22, 36) = 42.2 < 44, d(4,0) = 36 < 44,
    //                              d(4,1) = hypot(60, 36) = 70 >= 44, d(4,2) = 84 >= 44
    let _ = c5;
    let c5_exact = library(vec![
        rect_nm(BV0, 0, [0, 0, 40, 32]),
        rect_nm(BV0, 0, [76, 0, 116, 32]),
        rect_nm(BV0, 0, [100, 68, 140, 100]),
        rect_nm(BV0, 0, [38, 136, 78, 168]),
        rect_nm(BV0, 0, [-24, 68, 16, 100]),
    ]);
    assert_eq!(hit(&run_suite(&c5_exact, "mpt", 20.0), "BV0.MP.ODD.1"), 5);
}

#[test]
fn connectivity_flows_through_colored_mpt_masks() {
    // Two 16 x 16 nm SDCON pads 19 nm apart in y (< SDCON.2's 20 nm different-net y spacing)
    // bridged ONLY through stitched pre-coloured M0 (dt 1 + dt 2) on the frontside.
    let stitched_m0 = library(vec![
        rect_nm(SDCON, 0, [0, 0, 16, 16]),
        rect_nm(SDCON, 0, [0, 35, 16, 51]),
        rect_nm(VSD, 0, [2, 2, 14, 14]),
        rect_nm(VSD, 0, [2, 37, 14, 49]),
        rect_nm(M0, 1, [0, 0, 16, 30]),
        rect_nm(M0, 2, [0, 20, 16, 51]),
    ]);
    assert_eq!(
        hit(&run_decks(&stitched_m0, &["sdcon"], 20.0), "SDCON.2"),
        0,
        "stitched M0.c1 + M0.c2 must merge nets for SDCON.2"
    );
    // Remove M0.c2 -> nets disconnect and SDCON.2 fires.
    let broken_m0 = library(vec![
        rect_nm(SDCON, 0, [0, 0, 16, 16]),
        rect_nm(SDCON, 0, [0, 35, 16, 51]),
        rect_nm(VSD, 0, [2, 2, 14, 14]),
        rect_nm(VSD, 0, [2, 37, 14, 49]),
        rect_nm(M0, 1, [0, 0, 16, 30]),
    ]);
    assert!(hit(&run_decks(&broken_m0, &["sdcon"], 20.0), "SDCON.2") > 0);

    // Same two SDCON pads bridged ONLY through backside pre-coloured BV0 (dt 1 and dt 2).
    let colored_bv0 = library(vec![
        rect_nm(SDCON, 0, [0, 0, 16, 16]),
        rect_nm(SDCON, 0, [0, 35, 16, 51]),
        rect_nm(VBPR, 0, [2, 2, 14, 14]),
        rect_nm(VBPR, 0, [2, 37, 14, 49]),
        rect_nm(BPR, 0, [0, 0, 16, 16]),
        rect_nm(BPR, 0, [0, 35, 16, 51]),
        rect_nm(BV0, 1, [2, 2, 14, 14]),
        rect_nm(BV0, 2, [2, 37, 14, 49]),
        rect_nm(BM1, 0, [0, 0, 16, 51]),
    ]);
    assert_eq!(
        hit(&run_decks(&colored_bv0, &["sdcon"], 20.0), "SDCON.2"),
        0,
        "coloured BV0.c1/BV0.c2 must bridge BPR to BM1 for SDCON.2"
    );

    // Remove BV0.c2 -> nets disconnect and SDCON.2 fires.
    let broken_bv0 = library(vec![
        rect_nm(SDCON, 0, [0, 0, 16, 16]),
        rect_nm(SDCON, 0, [0, 35, 16, 51]),
        rect_nm(VBPR, 0, [2, 2, 14, 14]),
        rect_nm(VBPR, 0, [2, 37, 14, 49]),
        rect_nm(BPR, 0, [0, 0, 16, 16]),
        rect_nm(BPR, 0, [0, 35, 16, 51]),
        rect_nm(BV0, 1, [2, 2, 14, 14]),
        rect_nm(BM1, 0, [0, 0, 16, 51]),
    ]);
    assert!(hit(&run_decks(&broken_bv0, &["sdcon"], 20.0), "SDCON.2") > 0);
}

// ===========================================================================
// Section F: Memory redundant row/column repair, MBIST wrapper, and eFuse
// ===========================================================================

/// Valid 6 x 6 um (36 um^2 >= 25 um^2) memory macro with configurable spare band widths,
/// MBIST collar, and optional EFUSE + power rail.
fn memory_macro(row_h_um: f64, col_w_um: f64, collar_um: f64, with_efuse: bool) -> Vec<GdsElement> {
    let mut elems = vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 6.0, 6.0]),
        rect_um(REDROW, 0, [0.0, 0.0, 6.0, row_h_um]),
        rect_um(REDCOL, 0, [0.0, 0.0, col_w_um, 6.0]),
        rect_um(
            MBIST,
            0,
            [-collar_um, -collar_um, 6.0 + collar_um, 6.0 + collar_um],
        ),
    ];
    if with_efuse {
        // 2 x 2 um EFUSE (area 4 >= 1 um^2), separated 1.5 um (>= 1 um) from MEMARRAY,
        // overlapping an M12 rail (valid 1 x 2 um).
        elems.push(rect_um(EFUSE, 0, [7.5, 0.0, 9.5, 2.0]));
        elems.push(rect_um(M12, 0, [7.5, 0.0, 8.5, 2.0]));
    }
    elems
}

#[test]
fn section_f_memory_structural_rules_and_chip_efuse() {
    // Baseline compliant macro passes `memory`, `main`, and `chip` (for Section F rules).
    let good = library(memory_macro(0.336, 0.252, 0.5, true));
    assert!(run_suite(&good, "memory", 20.0).is_empty());
    let good_chip = run_decks(
        &good,
        &["memory_common", "memory_base", "memory_chip"],
        20.0,
    );
    assert!(
        good_chip.is_empty(),
        "compliant macro failed chip memory rules: {good_chip:?}"
    );

    // Small 4 x 4 um (16 um^2 < 25 um^2) array without spares or MBIST is clean.
    let small = library(vec![rect_um(MEMARRAY, 0, [0.0, 0.0, 4.0, 4.0])]);
    assert!(run_suite(&small, "memory", 20.0).is_empty());

    // Qualifying 6 x 6 um array missing REDROW, REDCOL, and MBIST fails all three.
    let bare_big = library(vec![rect_um(MEMARRAY, 0, [0.0, 0.0, 6.0, 6.0])]);
    let cb = run_suite(&bare_big, "memory", 20.0);
    assert!(hit(&cb, "MEM.RED.ROW.1") > 0);
    assert!(hit(&cb, "MEM.RED.COL.1") > 0);
    assert!(hit(&cb, "MEM.BIST.1") > 0);
    // Cell level skips all Section F rules.
    let cell_c = run_suite(&bare_big, "cell", 20.0);
    assert!(cell_c.keys().all(|k| !k.starts_with("MEM.")));

    // Protruding REDROW (MEM.RED.ROW.2) and short-span REDCOL (MEM.RED.COL.4).
    let bad_bands = library(vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 6.0, 6.0]),
        rect_um(REDROW, 0, [0.0, 0.0, 6.5, 0.4]), // sticks out right
        rect_um(REDCOL, 0, [0.0, 0.5, 0.3, 5.5]), // does not span full vertical height
        rect_um(MBIST, 0, [-0.5, -0.5, 6.5, 6.5]),
    ]);
    let cbd = run_suite(&bad_bands, "memory", 20.0);
    assert!(hit(&cbd, "MEM.RED.ROW.2") > 0);
    assert!(hit(&cbd, "MEM.RED.COL.4") > 0);

    // Array max area: 400 x 400 = 160000 um^2 passes; 401 x 400 = 160400 um^2 fails.
    let max_ok = library(vec![rect_um(MEMARRAY, 0, [0.0, 0.0, 400.0, 400.0])]);
    assert_eq!(
        hit(&run_decks(&max_ok, &["memory_common"], 20.0), "MEM.ARR.1"),
        0
    );
    let max_bad = library(vec![rect_um(MEMARRAY, 0, [0.0, 0.0, 401.0, 400.0])]);
    assert_eq!(
        hit(&run_decks(&max_bad, &["memory_common"], 20.0), "MEM.ARR.1"),
        1
    );

    // XVTGT overlapping MEMARRAY (MEM.TGT.1), orphan MBIST (MEM.BIST.3), flush MBIST (MEM.BIST.4).
    let bad_misc = library(vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 4.0, 4.0]),
        rect_um(XVTGT, 0, [1.0, 1.0, 2.0, 2.0]),
        rect_um(MBIST, 0, [0.0, 0.0, 4.0, 4.0]), // flush: zero collar area
        rect_um(MBIST, 0, [10.0, 10.0, 14.0, 14.0]), // orphan MBIST
    ]);
    let cm = run_suite(&bad_misc, "memory", 20.0);
    assert!(hit(&cm, "MEM.TGT.1") > 0);
    assert!(hit(&cm, "MEM.BIST.3") > 0);
    assert!(hit(&cm, "MEM.BIST.4") > 0);

    // EFUSE rules: too small (MEM.FUSE.2), too close (MEM.FUSE.3), unpowered (MEM.FUSE.4).
    let bad_fuse = library(vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 4.0, 4.0]),
        rect_um(EFUSE, 0, [4.5, 0.0, 5.0, 1.0]), // area 0.5 < 1, space 0.5 < 1, no M12/BM3
    ]);
    let cf = run_suite(&bad_fuse, "memory", 20.0);
    assert!(hit(&cf, "MEM.FUSE.2") > 0);
    assert!(hit(&cf, "MEM.FUSE.3") > 0);
    assert!(hit(&cf, "MEM.FUSE.4") > 0);

    // EFUSE powered by backside BM3 alone passes MEM.FUSE.4.
    let bm3_fuse = library(vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 4.0, 4.0]),
        rect_um(EFUSE, 0, [5.0, 0.0, 6.0, 1.0]),
        rect_um(BM3, 0, [5.0, 0.0, 6.0, 1.0]),
    ]);
    assert!(run_suite(&bm3_fuse, "memory", 20.0).is_empty());

    // Chip-level MEM.FUSE.1: repaired array without EFUSE passes block, fails chip;
    // chip with no repaired arrays skips MEM.FUSE.1.
    let no_fuse = library(memory_macro(0.336, 0.252, 0.5, false));
    assert!(run_suite(&no_fuse, "memory", 20.0).is_empty());
    assert_eq!(
        hit(&run_decks(&no_fuse, &["memory_chip"], 20.0), "MEM.FUSE.1"),
        1
    );
    let no_mem = library(vec![rect_um(RDL, 0, [0.0, 0.0, 5.0, 5.0])]);
    assert_eq!(
        hit(&run_decks(&no_mem, &["memory_chip"], 20.0), "MEM.FUSE.1"),
        0
    );
}

#[rstest]
#[case::spares2(0.336, 0.252, 0.50, ["p0", "p1_opt", "p1_nom"], ["p1_pes", "p2_opt", "p2_nom", "p2_pes"])]
#[case::spares3(0.504, 0.378, 0.62, ["p0", "p1_opt", "p1_nom", "p1_pes", "p2_opt"], ["p2_nom", "p2_pes"])]
#[case::spares4(0.672, 0.504, 0.74, ["p0", "p1_opt", "p1_nom", "p1_pes", "p2_opt", "p2_nom"], ["p2_pes"])]
#[case::spares5(0.840, 0.630, 0.86, ["p0", "p1_opt", "p1_nom", "p1_pes", "p2_opt", "p2_nom", "p2_pes"], [])]
fn section_f_memory_spares_and_collar_scale_across_profiles(
    #[case] row_h: f64,
    #[case] col_w: f64,
    #[case] collar: f64,
    #[case] pass_suites: impl IntoIterator<Item = &'static str>,
    #[case] fail_suites: impl IntoIterator<Item = &'static str>,
) {
    let lib = library(memory_macro(row_h, col_w, collar, true));
    for s in pass_suites {
        let c = run_suite(&lib, s, 20.0);
        assert_eq!(hit(&c, "MEM.RED.ROW.3"), 0, "{s} should pass MEM.RED.ROW.3");
        assert_eq!(hit(&c, "MEM.RED.COL.3"), 0, "{s} should pass MEM.RED.COL.3");
        assert_eq!(hit(&c, "MEM.BIST.2"), 0, "{s} should pass MEM.BIST.2");
    }
    for s in fail_suites {
        let c = run_suite(&lib, s, 20.0);
        assert!(
            hit(&c, "MEM.RED.ROW.3") > 0,
            "{s} should fail MEM.RED.ROW.3"
        );
        assert!(
            hit(&c, "MEM.RED.COL.3") > 0,
            "{s} should fail MEM.RED.COL.3"
        );
        assert!(hit(&c, "MEM.BIST.2") > 0, "{s} should fail MEM.BIST.2");
    }
}

// ===========================================================================
// Readings matched to XV2N's KLayout deck
// ===========================================================================

/// GATE.2 is XV2N's: two gates facing each other across x, less than 500 nm apart, must
/// be exactly 28 nm apart.  A row at the 42 nm pitch passes wherever it is drawn, and a
/// gap of 500 nm or more is no pair at all.
#[test]
fn gate_2_compares_facing_gates_in_any_frame() {
    // Five 14 nm gates at the 42 nm pitch, centred 3.5 nm off every multiple of 42 nm.
    let row: Vec<_> = (0..5)
        .map(|i| rect_dbu(GATE, 0, [84 * i + 7, 0, 84 * i + 35, 200]))
        .collect();
    let c = run_decks(&library(row), &["gate"], 20.0);
    assert!(
        c.is_empty(),
        "an off-grid row at the pitch is clean, got {c:?}"
    );

    // Two gates `gap` half-nm apart.
    for (gap, fails) in [
        (55, true),
        (56, false),
        (57, true),
        (200, true),
        (999, true),
        (1000, false),
        (1400, false),
    ] {
        let pair = library(vec![
            rect_dbu(GATE, 0, [0, 0, 28, 200]),
            rect_dbu(GATE, 0, [28 + gap, 0, 56 + gap, 200]),
        ]);
        let c = run_decks(&pair, &["gate"], 20.0);
        assert_eq!(
            hit(&c, "GATE.2") > 0,
            fails,
            "gap {} nm: {c:?}",
            gap as f64 / 2.0
        );
    }
    // Gates that do not face each other across x are no pair.
    let diagonal = library(vec![
        rect_nm(GATE, 0, [0, 0, 14, 100]),
        rect_nm(GATE, 0, [114, 110, 128, 210]),
    ]);
    assert_eq!(hit(&run_decks(&diagonal, &["gate"], 20.0), "GATE.2"), 0);
}

/// A relaxed metal's width reads under the projection metric, as XV2N's
/// `width(v, projection)`: a 360 nm wire jogging by 100 nm leaves 260 nm corner to
/// corner at the step and is no width violation, nor are two wires meeting at a corner,
/// which M12.S.2 reports instead.
#[test]
fn section_b_metal_width_reads_projection() {
    let jog = |layer| {
        poly_nm(
            layer,
            0,
            &[
                (0, 0),
                (1000, 0),
                (1000, 100),
                (2000, 100),
                (2000, 460),
                (1000, 460),
                (1000, 360),
                (0, 360),
            ],
        )
    };
    let c = run_decks(
        &library(vec![jog(M12), jog(BM3)]),
        &["relaxed_beol", "relaxed_backside"],
        20.0,
    );
    assert!(c.is_empty(), "a jogged 360 nm wire is clean, got {c:?}");

    let corner = library(vec![
        rect_nm(M12, 0, [0, 0, 2000, 360]),
        rect_nm(M12, 0, [2000, 360, 4000, 720]),
    ]);
    let c = run_decks(&corner, &["relaxed_beol"], 20.0);
    assert_eq!(hit(&c, "M12.W.1"), 0, "{c:?}");
    assert!(hit(&c, "M12.S.2") > 0, "{c:?}");
}

/// XV.TGT.1 measures the die the file draws: the top cell's extent over every layer and
/// label, as KLayout's `extent`.  A die whose far corner holds only a layer the target
/// rules do not read - M1, a boundary layer no deck reads, a layer the PDK does not
/// name, a label - is that large, whichever decks the run selects.
#[test]
fn section_d_chip_extent_is_the_whole_file() {
    let grid = [
        (2000.0, 3000.0, true),
        (6000.0, 3000.0, true),
        (2000.0, 9000.0, true),
        (6000.0, 9000.0, true),
    ];
    let far = [
        rect_um(M1, 0, [10000.0, 0.0, 10000.02, 0.02]),
        rect_um(BOUNDARY.0, BOUNDARY.1, [0.0, 0.0, 10000.0, 12000.0]),
        rect_um(777, 0, [10000.0, 0.0, 10000.02, 0.02]),
        GdsElement::GdsTextElem(gds21::GdsTextElem {
            string: "far".into(),
            layer: M12,
            texttype: 0,
            xy: GdsPoint::new(20_000_000, 0),
            ..Default::default()
        }),
    ];
    for shape in far {
        let mut lib = target_die(&grid);
        lib.structs[0].elems.push(shape.clone());
        for c in [
            run_decks(&lib, &["xv_targets"], 20.0),
            run_suite(&lib, "chip", 20.0),
        ] {
            assert!(hit(&c, "XV.TGT.1.M12_V11") > 0, "{shape:?}: {c:?}");
            assert!(hit(&c, "XV.TGT.1.BM3_BV2") > 0, "{shape:?}: {c:?}");
        }
    }
}

/// DC.1 reads two masks drawn edge to edge as a different-colour space of nothing, as
/// XV2N's `separation` does; a stitch overlaps and is ST.1's, and a via overlap OV.1's.
#[test]
fn section_e_abutting_masks_are_a_different_colour_space() {
    let kiss = library(vec![
        rect_nm(M0, 1, [0, 0, 40, 12]),
        rect_nm(M0, 2, [40, 0, 80, 12]),
        rect_nm(V0, 1, [0, 1000, 14, 1012]),
        rect_nm(V0, 2, [14, 1000, 28, 1012]),
    ]);
    let c = run_decks(&kiss, &["mpt"], 20.0);
    assert!(hit(&c, "M0.MP.DC.1") > 0, "{c:?}");
    assert!(hit(&c, "M0.MP.ST.1") > 0, "{c:?}");
    assert!(hit(&c, "V0.MP.DC.1") > 0, "{c:?}");
    assert!(hit(&c, "V0.MP.OV.1") > 0, "{c:?}");

    let overlap = library(vec![
        rect_nm(M0, 1, [0, 0, 40, 12]),
        rect_nm(M0, 2, [24, 0, 64, 12]),
        rect_nm(V0, 1, [0, 1000, 14, 1012]),
        rect_nm(V0, 2, [7, 1000, 21, 1012]),
    ]);
    let c = run_decks(&overlap, &["mpt"], 20.0);
    assert_eq!(hit(&c, "M0.MP.DC.1"), 0, "{c:?}");
    assert_eq!(hit(&c, "M0.MP.ST.1"), 0, "{c:?}");
    assert_eq!(hit(&c, "V0.MP.DC.1"), 0, "{c:?}");
    assert!(hit(&c, "V0.MP.OV.1") > 0, "{c:?}");
}

/// A spare band spans its array when each short edge touches one of the array's, as
/// XV2N's `not_interacting` reads it: a band that overhangs the array past its long
/// side, or lies against it outside, still spans it, and ROW.2 reports where it lies.
#[test]
fn section_f_spare_band_spans_when_its_short_edges_touch() {
    let band = |y0: f64, y1: f64| {
        library(vec![
            rect_um(MEMARRAY, 0, [0.0, 0.0, 6.0, 6.0]),
            rect_um(REDROW, 0, [0.0, y0, 6.0, y1]),
            rect_um(REDCOL, 0, [0.0, 0.0, 0.252, 6.0]),
            rect_um(MBIST, 0, [-0.5, -1.5, 6.5, 6.5]),
        ])
    };
    for (y0, y1) in [(-0.1, 0.236), (-0.336, 0.0)] {
        let c = run_decks(&band(y0, y1), &["memory_common", "memory_base"], 20.0);
        assert!(hit(&c, "MEM.RED.ROW.2") > 0, "{y0}..{y1}: {c:?}");
        assert_eq!(hit(&c, "MEM.RED.ROW.4"), 0, "{y0}..{y1}: {c:?}");
    }
    // Short of the array's right side: ROW.4.
    let short = library(vec![
        rect_um(MEMARRAY, 0, [0.0, 0.0, 6.0, 6.0]),
        rect_um(REDROW, 0, [0.0, 0.0, 5.0, 0.336]),
        rect_um(REDCOL, 0, [0.0, 0.0, 0.252, 6.0]),
        rect_um(MBIST, 0, [-0.5, -0.5, 6.5, 6.5]),
    ]);
    let c = run_decks(&short, &["memory_common", "memory_base"], 20.0);
    assert!(hit(&c, "MEM.RED.ROW.4") > 0, "{c:?}");
}

/// Every profile and corner has a chip suite: the block suite with MEM.FUSE.1, and with
/// XV.TGT.1 where the profile binds a cross-vendor edge (P1, P2; not P0).  The P1 cell
/// suites run each overlay corner without memory or chip rules.
#[test]
fn chip_and_cell_suites_cover_every_profile_and_corner() {
    let mut lib = target_die(&[(2000.0, 3000.0, true)]);
    lib.structs[0]
        .elems
        .extend(memory_macro(0.336, 0.252, 0.5, false));
    for (suite, targets) in [
        ("chip_p0", false),
        ("chip_p1_opt", true),
        ("chip", true),
        ("chip_p1_pes", true),
        ("chip_p2_opt", true),
        ("chip_p2_nom", true),
        ("chip_p2_pes", true),
    ] {
        let c = run_suite(&lib, suite, 20.0);
        assert_eq!(hit(&c, "MEM.FUSE.1"), 1, "{suite}: {c:?}");
        assert_eq!(hit(&c, "XV.TGT.1.M12_V11") > 0, targets, "{suite}: {c:?}");
        assert_eq!(hit(&c, "XV.TGT.1.BM3_BV2") > 0, targets, "{suite}: {c:?}");
    }
    for suite in ["p0", "p1_opt", "p2_pes", "cell_p1_opt", "cell_p1_pes"] {
        let c = run_suite(&lib, suite, 20.0);
        assert!(
            c.keys()
                .all(|k| !k.starts_with("XV.TGT") && k != "MEM.FUSE.1"),
            "{suite}: {c:?}"
        );
    }
    // The P1 cell suites read their own corner: V11 enclosed 12 nm by M12 along x is
    // short only at the pessimistic corner's 19 nm.
    for (enc_dbu, opt, pes) in [(24, false, true), (38, false, false)] {
        let lib = v11_m12_en_fixture(enc_dbu);
        let o = run_suite(&lib, "cell_p1_opt", 20.0);
        let p = run_suite(&lib, "cell_p1_pes", 20.0);
        assert_eq!(hit(&o, "V11.M12.EN.1") > 0, opt, "opt {enc_dbu}: {o:?}");
        assert_eq!(hit(&p, "V11.M12.EN.1") > 0, pes, "pes {enc_dbu}: {p:?}");
    }
}
