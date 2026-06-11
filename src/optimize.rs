//! Sheet layout and cut-path optimization.
//!
//! Optimizations applied (in order):
//! 1. **Shared-edge pairing** — parts with straight top edges and equal
//!    widths are mirror-butted so the laser cuts their common edge once.
//! 2. **Segment deduplication** — after layout, exactly coincident cut
//!    segments are collapsed to a single segment.
//! 3. **Polyline chaining** — surviving segments are re-chained into the
//!    longest possible continuous polylines (fewer pierce points).
//! 4. **Collinear merge** — runs of collinear micro-segments become one move.
//! 5. **Travel ordering** — polylines are ordered greedily nearest-first to
//!    minimise rapid-travel distance of the laser head.

use crate::geometry::{bbox_of, CutKind, Part, Path, Sheet, Vec2};
use std::collections::HashMap;

/// Arrange parts on the sheet. `spacing == 0` activates shared-edge pairing.
pub fn layout(mut parts: Vec<Part>, spacing: f64) -> Sheet {
    // Normalise every part so its bbox starts at (0,0).
    for part in &mut parts {
        if let Some((mn, _)) = part.bbox() {
            part.translate(Vec2::new(-mn.x, -mn.y));
        }
    }

    let mut placed: Vec<Part> = Vec::new();
    let shared = spacing <= 1e-9;

    if shared {
        // Pair flat-top parts of equal width: mirror one and stack it on top
        // of the other so the flat edges coincide -> one shared cut.
        let mut used = vec![false; parts.len()];
        let mut pairs: Vec<(usize, Option<usize>)> = Vec::new();
        for i in 0..parts.len() {
            if used[i] || !parts[i].flat_top {
                continue;
            }
            let wi = parts[i].width();
            let mut mate = None;
            for j in (i + 1)..parts.len() {
                if !used[j] || parts[j].flat_top {
                    if !used[j]
                        && parts[j].flat_top
                        && (parts[j].width() - wi).abs() < 1e-6
                    {
                        mate = Some(j);
                        break;
                    }
                }
            }
            used[i] = true;
            if let Some(j) = mate {
                used[j] = true;
            }
            pairs.push((i, mate));
        }
        for i in 0..parts.len() {
            if !used[i] {
                pairs.push((i, None));
                used[i] = true;
            }
        }

        let gap = 4.0; // gap between unpaired groups
        let mut x = 0.0;
        for (i, mate) in pairs {
            let mut a = parts[i].clone();
            let ha = a.height();
            a.translate(Vec2::new(x, 0.0));
            let wa = a.width();
            let mut group_w = wa;
            placed.push(a);
            if let Some(j) = mate {
                let mut b = parts[j].clone();
                // Mirror so b's flat top points down, then sit it exactly on
                // top of a: their flat edges coincide => duplicate segments.
                b.mirror_y();
                if let Some((mn, _)) = b.bbox() {
                    b.translate(Vec2::new(-mn.x, -mn.y));
                }
                b.translate(Vec2::new(x, ha));
                group_w = group_w.max(b.width());
                placed.push(b);
            }
            x += group_w + gap;
        }
    } else {
        // Simple shelf packing: rows of parts sorted by height.
        parts.sort_by(|a, b| b.height().partial_cmp(&a.height()).unwrap());
        let sheet_w: f64 = {
            let total: f64 = parts.iter().map(|p| p.width() + spacing).sum();
            (total / 2.0).max(parts.iter().map(|p| p.width()).fold(0.0, f64::max))
        };
        let (mut x, mut y, mut row_h) = (0.0, 0.0, 0.0f64);
        for mut part in parts {
            let (w, h) = (part.width(), part.height());
            if x > 1e-9 && x + w > sheet_w {
                x = 0.0;
                y += row_h + spacing;
                row_h = 0.0;
            }
            part.translate(Vec2::new(x, y));
            x += w + spacing;
            row_h = row_h.max(h);
            placed.push(part);
        }
    }

    Sheet { parts: placed }
}

type Key = (i64, i64);
fn key(p: Vec2) -> Key {
    ((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64)
}

/// Explode cut paths into unit segments, drop duplicates, chain back into
/// polylines, order for minimal travel. Engrave paths pass through (ordered
/// but never deduplicated). Returns the final, export-ready path list.
pub fn optimize(sheet: &Sheet) -> Vec<Path> {
    // 1. explode
    let mut seg_count: HashMap<(Key, Key), (Vec2, Vec2, usize)> = HashMap::new();
    let mut engraves: Vec<Path> = Vec::new();
    for path in sheet.all_paths() {
        if path.kind == CutKind::Engrave {
            engraves.push(path.clone());
            continue;
        }
        let n = path.points.len();
        if n < 2 {
            continue;
        }
        let last = if path.closed { n } else { n - 1 };
        for i in 0..last {
            let a = path.points[i];
            let b = path.points[(i + 1) % n];
            let (ka, kb) = (key(a), key(b));
            if ka == kb {
                continue;
            }
            let id = if ka < kb { (ka, kb) } else { (kb, ka) };
            let entry = seg_count.entry(id).or_insert((a, b, 0));
            entry.2 += 1;
        }
    }

    // 2. dedup: keep one copy of each coincident segment
    let mut segments: Vec<(Vec2, Vec2)> =
        seg_count.into_values().map(|(a, b, _)| (a, b)).collect();
    // deterministic order
    segments.sort_by(|s1, s2| {
        let k1 = (key(s1.0), key(s1.1));
        let k2 = (key(s2.0), key(s2.1));
        k1.cmp(&k2)
    });

    // 3. chain segments endpoint-to-endpoint
    let mut adjacency: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        adjacency.entry(key(*a)).or_default().push(i);
        adjacency.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut chains: Vec<Path> = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b) = segments[start];
        let mut pts = vec![a, b];
        // extend forward from the tail, then from the head
        for end in 0..2 {
            loop {
                let tip = if end == 0 { *pts.last().unwrap() } else { pts[0] };
                let candidates = adjacency.get(&key(tip)).cloned().unwrap_or_default();
                let mut found = None;
                for ci in candidates {
                    if !used[ci] {
                        found = Some(ci);
                        break;
                    }
                }
                let Some(ci) = found else { break };
                used[ci] = true;
                let (sa, sb) = segments[ci];
                let next = if key(sa) == key(tip) { sb } else { sa };
                if end == 0 {
                    pts.push(next);
                } else {
                    pts.insert(0, next);
                }
            }
        }
        let closed = pts.len() > 2 && key(pts[0]) == key(*pts.last().unwrap());
        if closed {
            pts.pop();
        }
        let mut path = Path::from_points(pts, closed, CutKind::Cut);
        // 4. merge collinear runs created by chaining
        path.simplify_collinear();
        chains.push(path);
    }

    // 5. travel ordering: inner paths (holes/slots) before outlines so parts
    //    don't drop free early, then greedy nearest-neighbour inside groups.
    let mut inner: Vec<Path> = Vec::new();
    let mut outer: Vec<Path> = Vec::new();
    // Heuristic: a closed path whose bbox is contained in another path's bbox
    // is "inner".
    let boxes: Vec<_> = chains.iter().map(|c| bbox_of(&c.points)).collect();
    for (i, c) in chains.iter().enumerate() {
        let Some((mn, mx)) = boxes[i] else { continue };
        let mut contained = false;
        for (j, other) in boxes.iter().enumerate() {
            if i == j {
                continue;
            }
            if let Some((omn, omx)) = other {
                if mn.x > omn.x && mn.y > omn.y && mx.x < omx.x && mx.y < omx.y {
                    contained = true;
                    break;
                }
            }
        }
        if contained {
            inner.push(c.clone());
        } else {
            outer.push(c.clone());
        }
    }
    let mut ordered = nearest_order(engraves, Vec2::new(0.0, 0.0));
    let cursor = ordered
        .last()
        .and_then(|p| p.points.last().copied())
        .unwrap_or(Vec2::new(0.0, 0.0));
    let inner_ordered = nearest_order(inner, cursor);
    let cursor = inner_ordered
        .last()
        .and_then(|p| p.points.last().copied())
        .unwrap_or(cursor);
    ordered.extend(inner_ordered);
    ordered.extend(nearest_order(outer, cursor));
    ordered
}

fn nearest_order(mut paths: Vec<Path>, start: Vec2) -> Vec<Path> {
    let mut out = Vec::with_capacity(paths.len());
    let mut cursor = start;
    while !paths.is_empty() {
        let mut best = 0;
        let mut best_d = f64::MAX;
        for (i, p) in paths.iter().enumerate() {
            if let Some(first) = p.points.first() {
                let d = (first.x - cursor.x).powi(2) + (first.y - cursor.y).powi(2);
                if d < best_d {
                    best_d = d;
                    best = i;
                }
            }
        }
        let p = paths.swap_remove(best);
        cursor = if p.closed {
            p.points.first().copied().unwrap_or(cursor)
        } else {
            p.points.last().copied().unwrap_or(cursor)
        };
        out.push(p);
    }
    out
}

/// Stats reported in the UI.
pub struct OptStats {
    pub paths: usize,
    pub cut_len: f64,
    pub pierce_points: usize,
}

pub fn stats(paths: &[Path]) -> OptStats {
    let mut cut_len = 0.0;
    for p in paths {
        let n = p.points.len();
        let last = if p.closed { n } else { n.saturating_sub(1) };
        for i in 0..last {
            let a = p.points[i];
            let b = p.points[(i + 1) % n];
            cut_len += ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        }
    }
    OptStats { paths: paths.len(), cut_len, pierce_points: paths.len() }
}
