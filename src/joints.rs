//! Kerf-compensated finger-joint edges (inset scheme).
//!
//! Every panel stays inside its nominal outer rectangle; joints are cut
//! *into* the rectangle. An edge alternates between "outer" segments
//! (fingers, offset 0) and "recessed" segments (gaps, offset = material
//! thickness, inward). Two panels mate when they share the same nominal
//! edge length (=> same segment grid) and opposite phases.
//!
//! Kerf compensation: the beam removes kerf/2 either side of the programmed
//! line, so finger flanks are shifted to make fingers `kerf` wider and gaps
//! `kerf` narrower; after cutting, both are nominal and the joint is snug.

use crate::geometry::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Edge starts (and, with an odd segment count, ends) with a finger.
    Finger,
    /// Edge starts recessed; complements a `Finger` edge of equal length.
    Gap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeStyle {
    /// Straight edge at the outer rectangle.
    Flat,
    /// Finger joint with the given phase.
    Joint(Phase),
}

impl EdgeStyle {
    /// Profile offset (inward from the outer rectangle) at the start of the
    /// edge — needed by the neighbouring edge to trim its span.
    pub fn start_depth(&self, t: f64) -> f64 {
        match self {
            EdgeStyle::Flat => 0.0,
            EdgeStyle::Joint(Phase::Finger) => 0.0,
            EdgeStyle::Joint(Phase::Gap) => t,
        }
    }
    /// Offset at the end of the edge. Segment counts are always odd, so the
    /// end state equals the start state.
    pub fn end_depth(&self, t: f64) -> f64 {
        self.start_depth(t)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct JointSpec {
    pub thickness: f64,
    pub kerf: f64,
    /// Target finger width; the actual width is len/n for odd n.
    pub finger: f64,
}

impl JointSpec {
    /// Odd segment count for an edge of length `len` (symmetric pattern).
    pub fn segments(&self, len: f64) -> usize {
        let mut n = (len / self.finger.max(0.5)).round().max(1.0) as usize;
        if n % 2 == 0 {
            n += 1;
        }
        n.max(3).min(999)
    }
}

/// Generate the points of one edge of a panel, walking counter-clockwise.
///
/// * `c0`/`c1`: nominal outer-rectangle corners the edge runs between.
/// * `inward`: unit normal pointing into the panel.
/// * `style`: this edge's joint style.
/// * `trim0`/`trim1`: how far the neighbouring edges' profiles cut into this
///   edge's span at each corner (their start/end depths).
///
/// The returned points include the (trimmed) start corner but not the end
/// corner — the next edge supplies it.
pub fn edge_points(
    c0: Vec2,
    c1: Vec2,
    inward: Vec2,
    style: EdgeStyle,
    spec: &JointSpec,
    trim0: f64,
    trim1: f64,
) -> Vec<Vec2> {
    let dx = c1.x - c0.x;
    let dy = c1.y - c0.y;
    let len = (dx * dx + dy * dy).sqrt();
    let dir = Vec2::new(dx / len, dy / len);
    let at = |d: f64, depth: f64| {
        Vec2::new(
            c0.x + dir.x * d + inward.x * depth,
            c0.y + dir.y * d + inward.y * depth,
        )
    };

    let t = spec.thickness;
    let mut pts = Vec::new();

    match style {
        EdgeStyle::Flat => {
            pts.push(at(trim0, 0.0));
        }
        EdgeStyle::Joint(phase) => {
            let n = spec.segments(len);
            let seg = len / n as f64;
            let k = spec.kerf;
            // depth of segment i
            let depth = |i: usize| -> f64 {
                let finger = match phase {
                    Phase::Finger => i % 2 == 0,
                    Phase::Gap => i % 2 == 1,
                };
                if finger { 0.0 } else { t }
            };
            // start corner (trimmed along the edge, at this edge's start depth)
            pts.push(at(trim0, depth(0)));
            let mut d_prev = depth(0);
            for i in 1..n {
                let d_next = depth(i);
                if (d_next - d_prev).abs() < 1e-12 {
                    continue;
                }
                // Kerf shift: entering a gap (depth t) => finger flank moves
                // forward (+k/2) to widen the finger / narrow the gap;
                // leaving a gap => flank moves backward (-k/2)? No:
                // leaving a gap means the next finger's leading flank — move
                // it *later* start? Fingers wider on both flanks: leading
                // flank of a finger moves backward (-k/2), trailing flank
                // forward (+k/2). Entering a gap == trailing flank of a
                // finger => +k/2. Leaving a gap == leading flank => -k/2.
                let shift = if d_next > d_prev { k / 2.0 } else { -k / 2.0 };
                let dd = (seg * i as f64 + shift).clamp(trim0 + 1e-6, len - trim1 - 1e-6);
                pts.push(at(dd, d_prev));
                pts.push(at(dd, d_next));
                d_prev = d_next;
            }
        }
    }
    let _ = trim1; // end corner handled by the following edge
    pts
}

/// Rectangular through-slots centred on a line (divider sockets etc.).
/// Slots are shrunk by the kerf so mating tabs of `tab_w × thickness`
/// end up snug after cutting.
pub fn slot_row(
    center: Vec2,
    dir: Vec2,
    normal: Vec2,
    span: f64,
    tab_w: f64,
    spec: &JointSpec,
    count: usize,
) -> Vec<Vec<Vec2>> {
    let mut slots = Vec::new();
    let t = spec.thickness;
    let k = spec.kerf;
    for i in 0..count {
        let c = span * (i as f64 + 0.5) / count as f64 - span / 2.0;
        let hw = (tab_w - k) / 2.0;
        let hh = (t - k) / 2.0;
        let p = |a: f64, b: f64| {
            Vec2::new(
                center.x + dir.x * (c + a) + normal.x * b,
                center.y + dir.y * (c + a) + normal.y * b,
            )
        };
        slots.push(vec![p(-hw, -hh), p(hw, -hh), p(hw, hh), p(-hw, hh)]);
    }
    slots
}
