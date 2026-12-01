// SPDX-FileCopyrightText: 2026 aesc silicon
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! CFET tests.
//!
//! The PDK translates chipforge_cfet's KLayout deck, `decks/cfet.lydrc`, so most of its
//! patterns are that project's own layouts with that deck's own verdicts.
//! `tests/data/cfet/static` holds the base layouts - the library's cells in both sheet
//! widths, an array of each bitcell, a routing pattern - and `mutants.tsv`, one line
//! per mutant: a base with one shape moved, resized, bent or deleted, the rules KLayout
//! reports for it, and the rules this PDK reports where they are not the same
//! (`gen/cfet/mutants.py` writes both). Every line is replayed here.
//!
//! The patterns under `tests/data/cfet/generated/<deck>/` (`gen/cfet`) are drawn for
//! what the mutants leave open: the rules none of them breaks, shapes that abut,
//! overlap or meet at a corner, and the two rules the PDK reads differently from the
//! KLayout deck on purpose.

use gds21::{GdsBoundary, GdsElement, GdsLibrary, GdsPoint, GdsStruct, GdsUnits};
use gdscheck::pdk::PdkConfig;
use gdscheck::violation::ViolationGeometry;
use gdscheck::{load_gds, run_drc, run_drc_with};
use rstest::rstest;
use std::collections::{BTreeMap, BTreeSet};

const STATIC: &str = "tests/data/cfet/static";

/// The layouts are drawn in nm on a 0.5 nm grid.
const DBU_PER_NM: i32 = 2;

/// Between the copies of a base, in DBU: past the 1 µm GATE.2's missing-gate layer
/// closes over, so no copy sees another.
const GAP: i32 = 1500 * DBU_PER_NM;

/// One line of `mutants.tsv`.
struct Mutant {
    line: usize,
    base: String,
    layer: String,
    /// The shape's box as the table writes it, and in DBU.
    at: String,
    bbox: [i32; 4],
    mutation: String,
    klayout: BTreeSet<String>,
    gdscheck: BTreeSet<String>,
}

fn rule_ids(field: &str) -> BTreeSet<String> {
    match field {
        "-" => BTreeSet::new(),
        ids => ids.split(',').map(str::to_string).collect(),
    }
}

fn mutants() -> Vec<Mutant> {
    let path = format!("{STATIC}/mutants.tsv");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.starts_with('#'))
        .map(|(n, l)| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 6, "{path}:{}: six fields", n + 1);
            let nm: Vec<f64> = f[2].split(' ').map(|v| v.parse().unwrap()).collect();
            let dbu = |v: f64| {
                let d = v * DBU_PER_NM as f64;
                assert_eq!(d, d.round(), "{path}:{}: {v} nm is off the grid", n + 1);
                d as i32
            };
            let klayout = rule_ids(f[4]);
            Mutant {
                line: n + 1,
                base: f[0].to_string(),
                layer: f[1].to_string(),
                at: f[2].to_string(),
                bbox: [dbu(nm[0]), dbu(nm[1]), dbu(nm[2]), dbu(nm[3])],
                mutation: f[3].to_string(),
                gdscheck: if f[5] == "=" {
                    klayout.clone()
                } else {
                    rule_ids(f[5])
                },
                klayout,
            }
        })
        .collect()
}

/// The box after `mutation`, as `gen/cfet/mutants.py` names them, or `None` when the
/// shape is deleted. A bend is a square step out of the lower right corner.
fn mutate([x0, y0, x1, y1]: [i32; 4], mutation: &str) -> Option<Vec<(i32, i32)>> {
    let rect = |a, b, c, d| Some(vec![(a, b), (c, b), (c, d), (a, d)]);
    let nm = |v: &str| v.parse::<i32>().unwrap() * DBU_PER_NM;
    let words: Vec<&str> = mutation.split(' ').collect();
    match words[..] {
        ["delete"] => None,
        ["shift", by] => {
            let d = nm(&by[1..]);
            match &by[..1] {
                "x" => rect(x0 + d, y0, x1 + d, y1),
                "y" => rect(x0, y0 + d, x1, y1 + d),
                _ => panic!("{mutation}"),
            }
        }
        ["grow", "left", d] => rect(x0 - nm(d), y0, x1, y1),
        ["grow", "right", d] => rect(x0, y0, x1 + nm(d), y1),
        ["grow", "bottom", d] => rect(x0, y0 - nm(d), x1, y1),
        ["grow", "top", d] => rect(x0, y0, x1, y1 + nm(d)),
        ["shrink", "left", d] => rect(x0 + nm(d), y0, x1, y1),
        ["shrink", "right", d] => rect(x0, y0, x1 - nm(d), y1),
        ["shrink", "bottom", d] => rect(x0, y0 + nm(d), x1, y1),
        ["shrink", "top", d] => rect(x0, y0, x1, y1 - nm(d)),
        ["bend", d] => {
            let d = nm(d);
            Some(vec![
                (x0, y0),
                (x1 + d, y0),
                (x1 + d, y0 + d),
                (x1, y0 + d),
                (x1, y1),
                (x0, y1),
            ])
        }
        _ => panic!("unknown mutation '{mutation}'"),
    }
}

/// A base layout's boxes, each with its GDS layer, in DBU.
fn base(name: &str) -> Vec<(i16, [i32; 4])> {
    let path = format!("{STATIC}/{name}.gds.gz");
    let lib = load_gds(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert!((lib.units.1 - 0.5e-9).abs() < 1e-15, "{path}: not 0.5 nm");
    let top = lib.structs.iter().find(|s| s.name == "TOP").unwrap();
    top.elems
        .iter()
        .map(|e| {
            let GdsElement::GdsBoundary(b) = e else {
                panic!("{path}: not a boundary")
            };
            assert!(
                b.datatype == 0 && b.xy.len() == 5,
                "{path}: not a drawn box"
            );
            let xs = b.xy.iter().map(|p| p.x);
            let ys = b.xy.iter().map(|p| p.y);
            let bbox = [
                xs.clone().min().unwrap(),
                ys.clone().min().unwrap(),
                xs.max().unwrap(),
                ys.max().unwrap(),
            ];
            (b.layer, bbox)
        })
        .collect()
}

fn boundary(layer: i16, pts: &[(i32, i32)], (dx, dy): (i32, i32)) -> GdsElement {
    let mut xy: Vec<GdsPoint> = pts
        .iter()
        .map(|&(x, y)| GdsPoint::new(x + dx, y + dy))
        .collect();
    xy.push(xy[0].clone());
    GdsElement::GdsBoundary(GdsBoundary {
        layer,
        datatype: 0,
        xy,
        ..Default::default()
    })
}

/// The rules each mutant of `base` breaks: the base, then one copy of it per mutant
/// with that mutant's shape changed, on a grid, in one run of the main suite. A marker
/// belongs to the copy whose cell of the grid it lies in. The untouched base must be
/// clean.
fn replay(name: &str, mutants: &[&Mutant]) -> Vec<BTreeSet<String>> {
    let pdk = PdkConfig::for_process("cfet").unwrap();
    let shapes = base(name);
    let (x0, y0) = (
        shapes.iter().map(|s| s.1[0]).min().unwrap(),
        shapes.iter().map(|s| s.1[1]).min().unwrap(),
    );
    let px = shapes.iter().map(|s| s.1[2]).max().unwrap() - x0 + GAP;
    let py = shapes.iter().map(|s| s.1[3]).max().unwrap() - y0 + GAP;
    let side = (mutants.len() as f64).sqrt() as i32 + 1;

    let mut elems = Vec::new();
    for n in 0..=mutants.len() {
        let at = ((n as i32 % side) * px, (n as i32 / side) * py);
        // The one shape this copy changes, and what it becomes.
        let changed = n.checked_sub(1).map(|i| {
            let m = mutants[i];
            let layer = pdk.layer(&m.layer).unwrap().gds_layer as i16;
            let shape = shapes
                .iter()
                .position(|&(l, b)| l == layer && b == m.bbox)
                .unwrap_or_else(|| panic!("line {}: {name} has no such shape", m.line));
            (shape, mutate(m.bbox, &m.mutation))
        });
        for (i, &(layer, [bx0, by0, bx1, by1])) in shapes.iter().enumerate() {
            match &changed {
                Some((shape, None)) if *shape == i => {}
                Some((shape, Some(pts))) if *shape == i => elems.push(boundary(layer, pts, at)),
                _ => elems.push(boundary(
                    layer,
                    &[(bx0, by0), (bx1, by0), (bx1, by1), (bx0, by1)],
                    at,
                )),
            }
        }
    }
    let mut top = GdsStruct::new("TOP");
    top.elems = elems;
    let mut lib = GdsLibrary::new("MUTANTS");
    lib.units = GdsUnits(0.0005, 0.5e-9);
    lib.structs = vec![top];

    let mut found = vec![BTreeSet::new(); mutants.len() + 1];
    for v in run_drc_with(&lib, "cfet", &[], Some("main"), "TOP", false).expect("DRC run failed") {
        let (x, y) = match v.geometry {
            ViolationGeometry::Point { x, y } => (x, y),
            ViolationGeometry::Edge { x1, y1, .. } => (x1, y1),
            ViolationGeometry::None => panic!("{name}: {} has no place", v.rule_id),
        };
        let dbu = |um: f64| (um * 1000.0 * DBU_PER_NM as f64).round() as i32;
        let col = (dbu(x) - x0 + GAP / 2).div_euclid(px);
        let row = (dbu(y) - y0 + GAP / 2).div_euclid(py);
        assert!((0..side).contains(&col) && row >= 0, "{name}: stray marker");
        found[(row * side + col) as usize].insert(v.rule_id);
    }
    assert!(found[0].is_empty(), "{name} is not clean: {:?}", found[0]);
    found.split_off(1)
}

/// Every mutant breaks the rules its line of the table gives this PDK, and no other.
#[test]
fn every_mutant_reads_as_pinned() {
    use rayon::prelude::*;
    let mutants = mutants();
    let mut by_base: BTreeMap<&str, Vec<&Mutant>> = BTreeMap::new();
    for m in &mutants {
        by_base.entry(&m.base).or_default().push(m);
    }
    let wrong: Vec<String> = by_base
        .par_iter()
        .flat_map(|(name, of_base)| {
            let found = replay(name, of_base);
            of_base
                .iter()
                .zip(found)
                .filter(|(m, got)| m.gdscheck != *got)
                .map(|(m, got)| {
                    format!(
                        "mutants.tsv:{}: {name} {} [{}] {}: expected {:?}, got {got:?}",
                        m.line, m.layer, m.at, m.mutation, m.gdscheck
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} mutants read otherwise:\n{}",
        wrong.len(),
        mutants.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
}

/// The rules the PDK reads differently from cfet.lydrc on purpose: a bend, read on the
/// merged layer where the KLayout deck reads each drawn polygon, and GATE.2.
fn read_differently(pdk: &PdkConfig) -> BTreeSet<String> {
    let mut ids = BTreeSet::from(["GATE.2".to_string()]);
    for deck in &pdk.decks {
        for r in pdk.load_deck(&deck.name).unwrap() {
            if r.check == "forbidden" && r.layers[0].name.ends_with("Bent") {
                ids.insert(r.id);
            }
        }
    }
    ids
}

/// The table's two columns - what KLayout reports and what this PDK does - differ on
/// those rules alone, and on each of them in the direction the audit gives.
#[test]
fn the_port_differs_from_the_klayout_deck_only_as_documented() {
    let pdk = PdkConfig::for_process("cfet").unwrap();
    let allowed = read_differently(&pdk);
    let (mut theirs, mut ours) = (BTreeSet::new(), BTreeSet::new());
    for m in mutants() {
        for id in m.klayout.symmetric_difference(&m.gdscheck) {
            assert!(
                allowed.contains(id),
                "mutants.tsv:{}: the tools differ on {id}",
                m.line
            );
        }
        theirs.extend(m.klayout.difference(&m.gdscheck).cloned());
        ours.extend(m.gdscheck.difference(&m.klayout).cloned());
    }
    // GATE.2's extra markers are KLayout's alone; a bend goes both ways.
    assert!(theirs.contains("GATE.2") && !ours.contains("GATE.2"));
    assert!(theirs.iter().any(|id| id != "GATE.2") && !ours.is_empty());
}

/// Every base is clean on its own, as a file.
#[test]
fn the_bases_are_clean() {
    let mut seen = 0;
    for entry in std::fs::read_dir(STATIC).unwrap() {
        let path = entry.unwrap().path();
        let path = path.to_str().unwrap();
        if path.ends_with(".gds.gz") {
            let found = run_drc(path, "cfet", &[], Some("main"), "TOP", false).unwrap();
            let ids: BTreeSet<&str> = found.iter().map(|v| v.rule_id.as_str()).collect();
            assert!(ids.is_empty(), "{path}: {ids:?}");
            seen += 1;
        }
    }
    let named: BTreeSet<String> = mutants().into_iter().map(|m| m.base).collect();
    assert_eq!(seen, named.len(), "a base without mutants, or the reverse");
}

/// Every rule in every deck has a pattern: a mutant that breaks it or a generated
/// fixture drawn for it. A fixture is `<rule>.<case>.<polarity>.gds.gz`, and names a
/// rule its deck still has.
#[test]
fn every_rule_has_a_pattern() {
    let pdk = PdkConfig::for_process("cfet").unwrap();
    let mut covered: BTreeSet<String> = mutants().into_iter().flat_map(|m| m.gdscheck).collect();
    let mut all = BTreeSet::new();
    for deck in &pdk.decks {
        let ids: BTreeSet<String> = pdk
            .load_deck(&deck.name)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        let dir = format!("tests/data/cfet/generated/{}", deck.name);
        // Not every deck needs a drawn pattern.
        for entry in std::fs::read_dir(&dir).into_iter().flatten() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let stem = name
                .strip_suffix(".gds.gz")
                .unwrap_or_else(|| panic!("{dir}/{name} is not a fixture"));
            let rule = stem.rsplitn(3, '.').last().unwrap();
            assert!(
                ids.contains(rule),
                "{dir}/{name}: {} has no rule {rule}",
                deck.name
            );
            covered.insert(rule.to_string());
        }
        all.extend(ids);
    }
    let missing: Vec<&String> = all.difference(&covered).collect();
    assert!(missing.is_empty(), "no pattern for {missing:?}");
}

// --- Generated patterns ---
// The counts follow the drawings: one marker for each space, enclosure or forbidden
// shape, two for a width, one for each of its edges. Each case runs its whole deck.

/// The fixture `<deck>/<rule>.<variant>` reports `count` of `rule` and nothing else
/// its deck checks, but for the rules in `ignore`.
fn pattern(deck: &str, rule: &str, variant: &str, count: usize, ignore: &[&str]) {
    let polarity = if count == 0 { "good" } else { "bad" };
    let path = format!("tests/data/cfet/generated/{deck}/{rule}.{variant}.{polarity}.gds.gz");
    let mut got = BTreeMap::new();
    for v in run_drc(&path, "cfet", &[deck], None, "TOP", false).expect("DRC run failed") {
        if !ignore.contains(&v.rule_id.as_str()) {
            *got.entry(v.rule_id).or_insert(0usize) += 1;
        }
    }
    let expected = if count == 0 {
        BTreeMap::new()
    } else {
        BTreeMap::from([(rule.to_string(), count)])
    };
    assert_eq!(got, expected, "{path}");
}

/// GATE.2: a row with ragged ends is clean. A gate off the pitch is too close on one
/// side and leaves a sliver on the other, a missing gate leaves one space, a gate
/// shorter than both neighbours one past each of its ends.
#[rstest]
#[case(0)]
#[case(5)]
fn gate_row(#[case] count: usize) {
    pattern("gate", "GATE.2", "row", count, &[]);
}

/// A cut against a sheet of either tier: the space, the cut that abuts a sheet - which
/// also touches it, GCUT.8 - the cut over a sheet, and the cut that ends on a gate's
/// edge, live or under a DUMMY.
#[rstest]
#[case("GCUT.ACT.1", "space", 0, &[])]
#[case("GCUT.ACT.1", "space", 3, &["GCUT.8"])]
#[case("GCUT.8", "over", 0, &[])]
#[case("GCUT.8", "over", 2, &[])]
#[case("GCUT.7", "edge", 0, &[])]
#[case("GCUT.7", "edge", 1, &[])]
fn gcut(#[case] rule: &str, #[case] variant: &str, #[case] count: usize, #[case] ignore: &[&str]) {
    pattern("gcut", rule, variant, count, ignore);
}

/// A sheet over a rail, short of the space and abutting it; and a sheet's ends, where a
/// break that meets part of the end is enough and a bare end is one marker.
#[rstest]
#[case("ACT_T.BPR.1", "space", 0)]
#[case("ACT_T.BPR.1", "space", 2)]
#[case("ACT_B.BPR.1", "space", 0)]
#[case("ACT_B.BPR.1", "space", 2)]
#[case("ACT_T.6", "end", 0)]
#[case("ACT_T.6", "end", 3)]
#[case("ACT_B.6", "end", 0)]
#[case("ACT_B.6", "end", 3)]
fn act(#[case] rule: &str, #[case] variant: &str, #[case] count: usize) {
    pattern("act", rule, variant, count, &[]);
}

/// A contact beside a gate, short of the space and abutting it; and .2, which two rail
/// contacts 10 nm apart pass and a signal contact fails against either kind.
#[rstest]
#[case("SDCON.GATE.1", "space", 0)]
#[case("SDCON.GATE.1", "space", 2)]
#[case("SDCON_B.GATE.1", "space", 0)]
#[case("SDCON_B.GATE.1", "space", 2)]
#[case("SDCON.2", "rail", 0)]
#[case("SDCON.2", "rail", 3)]
#[case("SDCON_B.2", "rail", 0)]
#[case("SDCON_B.2", "rail", 3)]
fn sdcon(#[case] rule: &str, #[case] variant: &str, #[case] count: usize) {
    pattern("sdcon", rule, variant, count, &[]);
}

/// The deep vias against the tier they pass: short beside it, above it and corner to
/// corner, abutting it either way, and over it - which VBPRT.7 alone allows. Each via
/// stands alone, outside the contact and the metal its other rules ask for.
#[rstest]
#[case("vsd", "VSDB.6", 0, &["VSDB.4", "VSDB.5"])]
#[case("vsd", "VSDB.6", 6, &["VSDB.4", "VSDB.5"])]
#[case("vsd", "VSDB.7", 0, &["VSDB.4", "VSDB.5"])]
#[case("vsd", "VSDB.7", 6, &["VSDB.4", "VSDB.5"])]
#[case("vbpr", "VBPRT.6", 0, &["VBPRT.4", "VBPRT.5"])]
#[case("vbpr", "VBPRT.6", 6, &["VBPRT.4", "VBPRT.5"])]
#[case("vbpr", "VBPRT.7", 0, &["VBPRT.4", "VBPRT.5"])]
#[case("vbpr", "VBPRT.7", 5, &["VBPRT.4", "VBPRT.5"])]
fn deep_via(#[case] deck: &str, #[case] rule: &str, #[case] count: usize, #[case] ignore: &[&str]) {
    pattern(deck, rule, "space", count, ignore);
}

/// A rail via on its rail, and off it.
#[rstest]
#[case(0)]
#[case(1)]
fn vbpr_lands_on_the_rail(#[case] count: usize) {
    pattern("vbpr", "VBPR.5", "rail", count, &[]);
}

/// A gate contact and a sheet: short above it for either tier, short corner to corner,
/// abutting it and over it. Half a nanometre beside it is clean.
#[rstest]
#[case(0)]
#[case(5)]
fn vg_to_act(#[case] count: usize) {
    pattern("vg", "VG.ACT.1", "space", count, &["VG.5", "VG.M0.1"]);
}

/// The corner-to-corner spacings: the nearest corner past the limit is clean, a DBU
/// nearer is not, and two corners exactly in line answer to the rule as well. The vias
/// stand alone, outside the metals their other rules ask for.
#[rstest]
#[case("m0", "M0.5", 0, &[])]
#[case("m0", "M0.5", 2, &[])]
#[case("v0", "V0.6", 0, &["V0.4", "V0.5"])]
#[case("v0", "V0.6", 2, &["V0.4", "V0.5"])]
#[case("m1", "M1.5", 0, &[])]
#[case("m1", "M1.5", 2, &[])]
#[case("v1", "V1.6", 0, &["V1.7", "V1.8"])]
#[case("v1", "V1.6", 2, &["V1.7", "V1.8"])]
#[case("m2", "M2.5", 0, &[])]
#[case("m2", "M2.5", 2, &[])]
fn corner_spacing(
    #[case] deck: &str,
    #[case] rule: &str,
    #[case] count: usize,
    #[case] ignore: &[&str],
) {
    pattern(deck, rule, "corner", count, ignore);
}

/// A bend is read on the merged layer: two rectangles that abut into an L are one, as
/// is an L drawn in one piece; an L squared off by a rectangle is none.
#[rstest]
#[case(0)]
#[case(2)]
fn a_bend_is_read_merged(#[case] count: usize) {
    pattern("m1", "M1.6", "merged", count, &[]);
}

/// V1's enclosures, each a DBU short on one side, and an M2 wire a DBU short.
#[rstest]
#[case("v1", "V1.M1.EN", "end", 0)]
#[case("v1", "V1.M1.EN", "end", 1)]
#[case("v1", "V1.M2.EN", "side", 0)]
#[case("v1", "V1.M2.EN", "side", 1)]
#[case("m2", "M2.2", "length", 0)]
#[case("m2", "M2.2", "length", 2)]
fn routing(#[case] deck: &str, #[case] rule: &str, #[case] variant: &str, #[case] count: usize) {
    pattern(deck, rule, variant, count, &[]);
}
