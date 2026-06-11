//! Box designs. All dimensions are OUTER dimensions in mm.

use crate::geometry::{CutKind, Part, Path, Sheet, Vec2};
use crate::joints::{edge_points, slot_row, EdgeStyle, JointSpec, Phase};

pub const DESIGN_NAMES: [&str; 4] = ["Closed Box", "Open Tray", "Divided Tray", "Hinged Box"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Design {
    ClosedBox,
    OpenTray,
    DividedTray,
    HingedBox,
}

impl Design {
    pub fn from_index(i: usize) -> Self {
        match i % 4 {
            0 => Design::ClosedBox,
            1 => Design::OpenTray,
            2 => Design::DividedTray,
            _ => Design::HingedBox,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Design::ClosedBox => DESIGN_NAMES[0],
            Design::OpenTray => DESIGN_NAMES[1],
            Design::DividedTray => DESIGN_NAMES[2],
            Design::HingedBox => DESIGN_NAMES[3],
        }
    }
}

#[derive(Clone, Debug)]
pub struct BoxParams {
    pub design: Design,
    /// Outer width (X), depth (Y), height (Z) in mm.
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub thickness: f64,
    pub kerf: f64,
    pub finger: f64,
    /// Dividers along the width (Divided Tray).
    pub dividers: u32,
    /// Living-hinge link columns (Hinged Box).
    pub hinge_columns: u32,
    /// Hexagonal ventilation pattern on the lid / top.
    pub hex_vents: bool,
    /// Gap between parts on the sheet; 0 enables shared-edge cuts.
    pub spacing: f64,
}

impl Default for BoxParams {
    fn default() -> Self {
        Self {
            design: Design::OpenTray,
            width: 120.0,
            depth: 80.0,
            height: 50.0,
            thickness: 3.0,
            kerf: 0.15,
            finger: 12.0,
            dividers: 2,
            hinge_columns: 12,
            hex_vents: false,
            spacing: 2.0,
        }
    }
}

impl BoxParams {
    pub fn spec(&self) -> JointSpec {
        JointSpec { thickness: self.thickness, kerf: self.kerf, finger: self.finger }
    }
}

/// Build a rectangular panel `w × h` whose four edges (bottom, right, top,
/// left, counter-clockwise from the origin) use the given styles.
pub fn panel(name: &str, w: f64, h: f64, edges: [EdgeStyle; 4], spec: &JointSpec) -> Part {
    let t = spec.thickness;
    let corners = [
        Vec2::new(0.0, 0.0),
        Vec2::new(w, 0.0),
        Vec2::new(w, h),
        Vec2::new(0.0, h),
    ];
    let inwards = [
        Vec2::new(0.0, 1.0),  // bottom
        Vec2::new(-1.0, 0.0), // right
        Vec2::new(0.0, -1.0), // top
        Vec2::new(1.0, 0.0),  // left
    ];
    let mut outline = Path::new(CutKind::Cut);
    outline.closed = true;
    for i in 0..4 {
        let prev = (i + 3) % 4;
        let next = (i + 1) % 4;
        // Neighbour profiles trim this edge's span at the corners.
        let trim0 = edges[prev].end_depth(t);
        let trim1 = edges[next].start_depth(t);
        for p in edge_points(corners[i], corners[next], inwards[i], edges[i], spec, trim0, trim1) {
            outline.push(p);
        }
    }
    outline.simplify_collinear();
    let mut part = Part::new(name);
    part.paths.push(outline);
    part
}

/// Hexagonal ventilation grid clipped to a margin inside `w × h`.
fn add_hex_vents(part: &mut Part, w: f64, h: f64, t: f64) {
    let margin = (3.0 * t).max(8.0);
    let r = 4.0; // hex circumradius
    let dx = r * 3.0;
    let dy = r * 3f64.sqrt() / 2.0 * 2.0 * 0.866; // row pitch
    let mut row = 0;
    let mut y = margin + r;
    while y + r <= h - margin {
        let x_off = if row % 2 == 1 { dx / 2.0 } else { 0.0 };
        let mut x = margin + r + x_off;
        while x + r <= w - margin {
            let mut hexagon = Path::new(CutKind::Cut);
            hexagon.closed = true;
            for i in 0..6 {
                let a = std::f64::consts::PI / 3.0 * i as f64 + std::f64::consts::PI / 6.0;
                hexagon.push(Vec2::new(x + r * a.cos(), y + r * a.sin()));
            }
            part.paths.push(hexagon);
            x += dx;
        }
        y += dy;
        row += 1;
    }
}

use EdgeStyle::{Flat, Joint};
use Phase::{Finger, Gap};

/// Closed six-panel box.
fn closed_box(p: &BoxParams) -> Vec<Part> {
    let s = p.spec();
    let (x, y, z) = (p.width, p.depth, p.height);
    let mut top = panel("top", x, y, [Joint(Gap); 4], &s);
    let bottom = panel("bottom", x, y, [Joint(Gap); 4], &s);
    if p.hex_vents {
        add_hex_vents(&mut top, x, y, p.thickness);
    }
    let front = panel("front", x, z, [Joint(Finger); 4], &s);
    let back = panel("back", x, z, [Joint(Finger); 4], &s);
    // Left/right: bottom+top edges are fingers (into top/bottom panels),
    // vertical edges are gaps (receiving front/back fingers).
    let lr = [Joint(Finger), Joint(Gap), Joint(Finger), Joint(Gap)];
    let left = panel("left", y, z, lr, &s);
    let right = panel("right", y, z, lr, &s);
    vec![bottom, top, front, back, left, right]
}

/// Five-panel open-top tray. Wall top edges are flat — the layout engine
/// can butt two flat edges together for a single shared cut.
fn open_tray(p: &BoxParams) -> Vec<Part> {
    let s = p.spec();
    let (x, y, z) = (p.width, p.depth, p.height);
    let bottom = panel("bottom", x, y, [Joint(Gap); 4], &s);
    let fb = [Joint(Finger), Joint(Finger), Flat, Joint(Finger)];
    let mut front = panel("front", x, z, fb, &s);
    let mut back = panel("back", x, z, fb, &s);
    front.flat_top = true;
    back.flat_top = true;
    let lr = [Joint(Finger), Joint(Gap), Flat, Joint(Gap)];
    let mut left = panel("left", y, z, lr, &s);
    let mut right = panel("right", y, z, lr, &s);
    left.flat_top = true;
    right.flat_top = true;
    if p.hex_vents {
        add_hex_vents(&mut front, x, z, p.thickness);
        add_hex_vents(&mut back, x, z, p.thickness);
    }
    vec![bottom, front, back, left, right]
}

/// Open tray with vertical dividers along the width. Dividers carry two
/// bottom tabs that drop into kerf-tight slots in the floor, plus side
/// tabs into the front/back walls.
fn divided_tray(p: &BoxParams) -> Vec<Part> {
    let s = p.spec();
    let (x, y, z) = (p.width, p.depth, p.height);
    let t = p.thickness;
    let mut parts = open_tray(p);
    let n = p.dividers.max(1) as usize;
    let tab_w = p.finger.min(y / 4.0);

    for i in 0..n {
        let cx = x * (i as f64 + 1.0) / (n as f64 + 1.0);

        // Slots in the floor (parts[0] is "bottom").
        let bottom = &mut parts[0];
        for quad in slot_row(
            Vec2::new(cx, y / 2.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 0.0),
            y - 2.0 * t,
            tab_w,
            &s,
            2,
        ) {
            bottom.paths.push(Path::from_points(quad, true, CutKind::Cut));
        }

        // The divider itself: (y - 2t) wide, (z - t) tall, with two tabs of
        // height t on the bottom edge, kerf-widened to match the slots.
        let w = y - 2.0 * t;
        let h = z - t;
        let k = p.kerf;
        let mut outline = Path::new(CutKind::Cut);
        outline.closed = true;
        let tab_positions: Vec<f64> =
            (0..2).map(|j| w * (j as f64 + 0.5) / 2.0).collect();
        // bottom edge with downward tabs
        outline.push(Vec2::new(0.0, 0.0));
        for &c in &tab_positions {
            let hw = (tab_w + k) / 2.0; // wider by kerf for a snug fit
            outline.push(Vec2::new(c - hw, 0.0));
            outline.push(Vec2::new(c - hw, -t));
            outline.push(Vec2::new(c + hw, -t));
            outline.push(Vec2::new(c + hw, 0.0));
        }
        outline.push(Vec2::new(w, 0.0));
        outline.push(Vec2::new(w, h));
        outline.push(Vec2::new(0.0, h));
        let mut div = Part::new(format!("divider {}", i + 1));
        div.flat_top = true;
        div.paths.push(outline);
        parts.push(div);
    }
    parts
}

/// Open tray plus a wrap-over lid joined by a living hinge. The lid is one
/// flat part: a top face, a flexible hinge band (column pattern of long
/// relief cuts), and a short back flap that glues/screws to the back wall.
/// A thumb scallop is cut into the front edge for easy opening.
fn hinged_box(p: &BoxParams) -> Vec<Part> {
    let mut parts = open_tray(p);
    let (x, y) = (p.width, p.depth);
    let t = p.thickness;

    // Hinge band wraps the back top edge through 90°. A comfortable bend
    // radius for plywood living hinges is ~4× material thickness, so the
    // band length is the quarter-circle arc at that radius (min 20 mm).
    let band = (std::f64::consts::FRAC_PI_2 * 4.0 * t).max(20.0);
    let flap = (p.height * 0.4).max(15.0);
    let lid_len = flap + band + y + t; // flap + hinge + top + front lip
    let mut lid = Part::new("lid");

    let mut outline = Path::new(CutKind::Cut);
    outline.closed = true;
    outline.push(Vec2::new(0.0, 0.0));
    outline.push(Vec2::new(x, 0.0));
    outline.push(Vec2::new(x, lid_len));
    // Thumb scallop centred on the front (far) edge: half-circle inward.
    let r = (x * 0.12).clamp(6.0, 15.0);
    let cx = x / 2.0;
    let mut i = 0;
    while i <= 24 {
        let a = std::f64::consts::PI * i as f64 / 24.0; // 0..pi
        outline.push(Vec2::new(cx + r * a.cos(), lid_len - r * a.sin()));
        i += 1;
    }
    outline.push(Vec2::new(0.0, lid_len));
    lid.paths.push(outline);

    // Living hinge: alternating columns of long relief cuts inside the band
    // located between y0..y0+band (measured from the flap end).
    let y0 = flap;
    let cols = p.hinge_columns.max(4) as usize;
    let pitch = x / cols as f64;
    let link = 2.0_f64; // uncut bridge length at cut ends
    // Choose rows so each relief cut is at least ~8 mm long.
    let rows = ((band / (8.0 + link)).floor() as usize).clamp(1, 8);
    let row_h = band / rows as f64;
    for c in 0..=cols {
        let lx = c as f64 * pitch;
        if lx <= 0.5 || lx >= x - 0.5 {
            continue;
        }
        let stagger = c % 2 == 1;
        let mut r0 = 0;
        while r0 < rows {
            let (y_a, y_b) = if stagger {
                // staggered columns: cuts shifted half a row
                (
                    y0 + (r0 as f64 - 0.5) * row_h + link / 2.0,
                    y0 + (r0 as f64 + 0.5) * row_h - link / 2.0,
                )
            } else {
                (
                    y0 + r0 as f64 * row_h + link / 2.0,
                    y0 + (r0 as f64 + 1.0) * row_h - link / 2.0,
                )
            };
            let y_a = y_a.max(y0);
            let y_b = y_b.min(y0 + band);
            if y_b - y_a > 1.0 {
                lid.paths.push(Path::from_points(
                    vec![Vec2::new(lx, y_a), Vec2::new(lx, y_b)],
                    false,
                    CutKind::Cut,
                ));
            }
            r0 += 1;
        }
    }

    // Engraved fold guides at the band boundaries.
    for yy in [y0, y0 + band] {
        lid.paths.push(Path::from_points(
            vec![Vec2::new(2.0, yy), Vec2::new(x - 2.0, yy)],
            false,
            CutKind::Engrave,
        ));
    }

    if p.hex_vents {
        // vents on the top face region of the lid
        let mut face = Part::new("tmp");
        add_hex_vents(&mut face, x, y - 2.0 * t, t);
        for mut path in face.paths {
            path.translate(Vec2::new(0.0, y0 + band + t));
            lid.paths.push(path);
        }
    }

    parts.push(lid);
    parts
}

pub fn build(p: &BoxParams) -> Sheet {
    let parts = match p.design {
        Design::ClosedBox => closed_box(p),
        Design::OpenTray => open_tray(p),
        Design::DividedTray => divided_tray(p),
        Design::HingedBox => hinged_box(p),
    };
    Sheet { parts }
}
