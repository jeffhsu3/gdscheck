// SPDX-FileCopyrightText: 2026 aesc silicon
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Multi-patterning colourability (`colorable`): checks whether the merged regions of a
//! layer can be assigned at most `colors` masks (`colors: 2` for LELE, `3` for LELELE)
//! such that no two regions closer than `value` µm (Euclidean) share a mask.
//!
//! Regions are stitched across tile boundaries with [`stitch_labeled`], and conflict edges
//! are gathered between every pair of core pieces whose tiles lie within `ceil(limit /
//! tile_dbu)` tiles of each other, so results are identical at any tile size.  For
//! `colors: 2`, BFS 2-colouring extracts the exact odd cycles (3-cycles, 5-cycles, ...)
//! via lowest-common-ancestor walks; for `colors >= 3`, backtracking over each connected
//! component flags components that admit no valid `k`-colouring.

use crate::geom::{Limit, Outline, boxes_within, closest_approach};
use crate::layout::FlatLayout;
use crate::merge::{MergedPoly, SharedCache, poly_bbox, stitch_labeled};
use crate::pdk::RuleDefinition;
use crate::violation::Violation;
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap, VecDeque};

/// `colorable`: every layer named must be `k`-colourable at conflict spacing `value` µm.
pub fn run(
    rule: &RuleDefinition,
    layout: &FlatLayout,
    dbu_to_um: f64,
    merged: &SharedCache,
) -> Vec<Violation> {
    if rule.layers.is_empty() {
        eprintln!("[{}] colorable needs at least one layer", rule.id);
        return vec![];
    }
    let colors = match rule.num("colors") {
        None => 2usize,
        Some(v) if v >= 2.0 && v.fract() == 0.0 => v as usize,
        Some(v) => {
            eprintln!(
                "[{}] colorable: `colors` must be an integer >= 2, not `{v}`",
                rule.id
            );
            return vec![];
        }
    };
    let limit = Limit::at_least(rule.value, dbu_to_um).dbu();
    if limit <= 0 {
        return vec![];
    }

    let mut out = Vec::new();
    for layer in &rule.layers {
        println!(
            "[{}] Checking {}-colourability at < {:.4} µm on layer {}",
            rule.id, colors, rule.value, layer.name
        );
        let key = (layer.gds_layer as i16, layer.gds_datatype as i16);
        merged.ensure(layout, key.0, key.1);
        let tile_dbu = merged.tile_dbu();
        let labeled = stitch_labeled(&merged.tiles(key.0, key.1), tile_dbu);
        let n = labeled.regions.len();
        if n <= colors {
            continue;
        }

        // Precompute bounding boxes once per tile piece (sorted by left x for sweep-line
        // pruning).  Outlines are constructed lazily inside each worker only when boxes
        // fall within `limit`, avoiding work on sparse shapes.
        type Piece<'a> = (usize, (i64, i64, i64, i64), &'a MergedPoly);
        struct TilePieces<'a> {
            items: Vec<Piece<'a>>,
        }
        let tile_map: HashMap<(i32, i32), TilePieces<'_>> = labeled
            .by_tile
            .par_iter()
            .map(|(&coord, polys)| {
                let mut items: Vec<Piece<'_>> = polys
                    .iter()
                    .map(|(p, rid)| {
                        let (x0, y0, x1, y1) = poly_bbox(p);
                        (*rid, (x0 as i64, y0 as i64, x1 as i64, y1 as i64), p)
                    })
                    .collect();
                items.sort_unstable_by_key(|(_, b, _)| b.0);
                (coord, TilePieces { items })
            })
            .collect();

        let tile_reach = ((limit + tile_dbu as i64 - 1) / tile_dbu as i64).max(1) as i32;
        let coords: Vec<(i32, i32)> = tile_map.keys().copied().collect();

        let edge_sets: Vec<Vec<(usize, usize)>> = coords
            .par_iter()
            .map(|&(tx, ty)| {
                let mut local = Vec::new();
                let a = &tile_map[&(tx, ty)].items;
                // Pairs within the same tile (sweep-line on x0).
                for i in 0..a.len() {
                    let (ra, ba, pa) = a[i];
                    let mut oa: Option<Outline<'_>> = None;
                    for &(rb, bb, pb) in a.iter().skip(i + 1) {
                        if bb.0 - ba.2 >= limit {
                            break;
                        }
                        if ra == rb || !boxes_within(ba, bb, limit) {
                            continue;
                        }
                        let oa_ref = oa.get_or_insert_with(|| Outline::new(pa));
                        let ob = Outline::new(pb);
                        if closest_approach(oa_ref, &ob, limit).is_some() {
                            local.push((ra.min(rb), ra.max(rb)));
                        }
                    }
                }
                // Pairs against neighbouring tiles with strictly greater coordinates.
                for dx in -tile_reach..=tile_reach {
                    for dy in -tile_reach..=tile_reach {
                        let nb = (tx + dx, ty + dy);
                        if nb <= (tx, ty) {
                            continue;
                        }
                        let Some(b_tile) = tile_map.get(&nb) else {
                            continue;
                        };
                        let b = &b_tile.items;
                        let mut j_start = 0usize;
                        for &(ra, ba, pa) in a {
                            while j_start < b.len() && ba.0 - b[j_start].1.2 >= limit {
                                j_start += 1;
                            }
                            let mut oa: Option<Outline<'_>> = None;
                            for &(rb, bb, pb) in b.iter().skip(j_start) {
                                if bb.0 - ba.2 >= limit {
                                    break;
                                }
                                if ra == rb || !boxes_within(ba, bb, limit) {
                                    continue;
                                }
                                let oa_ref = oa.get_or_insert_with(|| Outline::new(pa));
                                let ob = Outline::new(pb);
                                if closest_approach(oa_ref, &ob, limit).is_some() {
                                    local.push((ra.min(rb), ra.max(rb)));
                                }
                            }
                        }
                    }
                }
                local
            })
            .collect();

        let mut edges: Vec<(usize, usize)> = edge_sets.into_iter().flatten().collect();
        if edges.is_empty() {
            continue;
        }
        edges.sort_unstable();
        edges.dedup();

        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (u, v) in edges {
            adj[u].push(v);
            adj[v].push(u);
        }

        let bad = if colors == 2 {
            find_odd_cycles(&adj)
        } else {
            find_uncolorable(&adj, colors)
        };

        for rid in bad {
            let (mx, my) = labeled.regions[rid].marker;
            let (x, y) = (mx * dbu_to_um, my * dbu_to_um);
            out.push(Violation::point(
                &rule.id,
                "Multi-patterning colouring conflict",
                format!(
                    "{} cannot be {}-coloured at < {:.4} µm spacing at ({x:.4}, {y:.4}) µm",
                    layer.name, colors, rule.value
                ),
                x,
                y,
            ));
        }
    }
    out
}

/// Exact BFS 2-colouring: every same-colour edge traces back along BFS parents to its
/// lowest common ancestor, returning the exact vertices participating in odd cycles.
fn find_odd_cycles(adj: &[Vec<usize>]) -> BTreeSet<usize> {
    let n = adj.len();
    let mut color = vec![-1i8; n];
    let mut parent = vec![usize::MAX; n];
    let mut depth = vec![0usize; n];
    let mut bad = BTreeSet::new();
    let mut q = VecDeque::new();

    for start in 0..n {
        if color[start] != -1 || adj[start].is_empty() {
            continue;
        }
        color[start] = 0;
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            for &v in &adj[u] {
                if color[v] == -1 {
                    color[v] = 1 - color[u];
                    parent[v] = u;
                    depth[v] = depth[u] + 1;
                    q.push_back(v);
                } else if color[v] == color[u] {
                    let (mut a, mut b) = (u, v);
                    while depth[a] > depth[b] {
                        bad.insert(a);
                        a = parent[a];
                    }
                    while depth[b] > depth[a] {
                        bad.insert(b);
                        b = parent[b];
                    }
                    while a != b {
                        bad.insert(a);
                        bad.insert(b);
                        a = parent[a];
                        b = parent[b];
                    }
                    bad.insert(a);
                }
            }
        }
    }
    bad
}

/// Exact `k`-colourability (`k >= 3`) per connected component via highest-degree-first
/// backtracking with a step cap so pathological dense graphs stay bounded.
fn find_uncolorable(adj: &[Vec<usize>], colors: usize) -> BTreeSet<usize> {
    const STEP_LIMIT: usize = 50_000;
    let n = adj.len();
    let mut seen = vec![false; n];
    let mut bad = BTreeSet::new();
    let mut q = VecDeque::new();

    for start in 0..n {
        if seen[start] || adj[start].is_empty() {
            continue;
        }
        let mut comp = Vec::new();
        seen[start] = true;
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    q.push_back(v);
                }
            }
        }
        if comp.len() <= colors {
            continue;
        }
        comp.sort_by(|a, b| adj[*b].len().cmp(&adj[*a].len()).then_with(|| a.cmp(b)));
        let mut col = vec![-1i32; n];
        let mut steps = 0usize;
        if !backtrack_color(&comp, 0, adj, colors, &mut col, &mut steps, STEP_LIMIT) {
            bad.extend(comp);
        }
    }
    bad
}

fn backtrack_color(
    comp: &[usize],
    pos: usize,
    adj: &[Vec<usize>],
    colors: usize,
    col: &mut [i32],
    steps: &mut usize,
    limit: usize,
) -> bool {
    if pos == comp.len() {
        return true;
    }
    *steps += 1;
    if *steps > limit {
        return false;
    }
    let u = comp[pos];
    let mut used = 0u64;
    for &v in &adj[u] {
        let c = col[v];
        if c >= 0 && (c as usize) < 64 {
            used |= 1u64 << (c as usize);
        }
    }
    for c in 0..colors {
        if c < 64 && (used & (1u64 << c)) != 0 {
            continue;
        }
        col[u] = c as i32;
        if backtrack_color(comp, pos + 1, adj, colors, col, steps, limit) {
            return true;
        }
        col[u] = -1;
    }
    false
}

/// Shift every vertex of `poly` by `(dx, dy)` DBU; shared with shifted-overlap checks.
pub(crate) fn shift_poly(poly: &MergedPoly, dx: i32, dy: i32) -> MergedPoly {
    let shift_pt = |p: &crate::merge::IntPoint| {
        crate::merge::IntPoint::new(p.x.saturating_add(dx), p.y.saturating_add(dy))
    };
    MergedPoly {
        outer: poly.outer.iter().map(shift_pt).collect(),
        holes: poly
            .holes
            .iter()
            .map(|h| h.iter().map(shift_pt).collect::<Vec<_>>())
            .collect::<Vec<_>>()
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(n: usize, edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
        let mut adj = vec![Vec::new(); n];
        for &(u, v) in edges {
            adj[u].push(v);
            adj[v].push(u);
        }
        adj
    }

    #[test]
    fn two_color_flags_exact_odd_cycle_vertices_only() {
        // Triangle 0-1-2 with an attached tail 2-3-4; only 0, 1, 2 form the odd cycle.
        let adj = graph(5, &[(0, 1), (1, 2), (2, 0), (2, 3), (3, 4)]);
        assert_eq!(find_odd_cycles(&adj), BTreeSet::from([0, 1, 2]));
        // Even 4-cycle is 2-colourable.
        let c4 = graph(4, &[(0, 1), (1, 2), (2, 3), (3, 0)]);
        assert!(find_odd_cycles(&c4).is_empty());
    }

    #[test]
    fn k_color_distinguishes_three_colorable_and_k4() {
        // Odd 5-cycle is 3-colourable.
        let c5 = graph(5, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)]);
        assert!(find_uncolorable(&c5, 3).is_empty());
        // Complete graph K4 is not 3-colourable, but is 4-colourable.
        let k4 = graph(4, &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]);
        assert_eq!(find_uncolorable(&k4, 3), BTreeSet::from([0, 1, 2, 3]));
        assert!(find_uncolorable(&k4, 4).is_empty());
    }
}
