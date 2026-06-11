//! Core 2D geometry: points, polylines ("paths"), parts and transforms.
//! Everything is in millimetres, Y-up in design space (exporters flip as needed).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
    #[allow(dead_code)]
    pub fn scale(self, s: f64) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

/// How a path should be processed by the laser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutKind {
    /// Through-cut (outer profiles, slots, hinge kerfs)
    Cut,
    /// Surface engraving (labels)
    Engrave,
}

/// An open or closed polyline.
#[derive(Clone, Debug)]
pub struct Path {
    pub points: Vec<Vec2>,
    pub closed: bool,
    pub kind: CutKind,
}

impl Path {
    pub fn new(kind: CutKind) -> Self {
        Self { points: Vec::new(), closed: false, kind }
    }

    pub fn from_points(points: Vec<Vec2>, closed: bool, kind: CutKind) -> Self {
        Self { points, closed, kind }
    }

    pub fn push(&mut self, p: Vec2) {
        // Skip exact duplicates that would create zero-length segments.
        if let Some(last) = self.points.last() {
            if (last.x - p.x).abs() < 1e-9 && (last.y - p.y).abs() < 1e-9 {
                return;
            }
        }
        self.points.push(p);
    }

    pub fn translate(&mut self, d: Vec2) {
        for p in &mut self.points {
            *p = p.add(d);
        }
    }

    /// Drop intermediate points that are collinear with their neighbours.
    /// This is one of the "line optimizations": finger-joint generators emit
    /// many tiny collinear steps; merging them shrinks files and lets the
    /// laser controller run long smooth moves instead of many micro-segments.
    pub fn simplify_collinear(&mut self) {
        if self.points.len() < 3 {
            return;
        }
        let mut out: Vec<Vec2> = Vec::with_capacity(self.points.len());
        let n = self.points.len();
        for i in 0..n {
            let prev = if i == 0 {
                if self.closed { self.points[n - 1] } else { self.points[0] }
            } else {
                self.points[i - 1]
            };
            let cur = self.points[i];
            let next = if i == n - 1 {
                if self.closed { self.points[0] } else { self.points[n - 1] }
            } else {
                self.points[i + 1]
            };
            let keep_endpoint = !self.closed && (i == 0 || i == n - 1);
            let ax = cur.x - prev.x;
            let ay = cur.y - prev.y;
            let bx = next.x - cur.x;
            let by = next.y - cur.y;
            let cross = ax * by - ay * bx;
            // Keep the vertex when direction changes (or it's an open endpoint).
            if keep_endpoint || cross.abs() > 1e-7 || (ax == 0.0 && ay == 0.0) {
                out.push(cur);
            }
        }
        if out.len() >= 2 {
            self.points = out;
        }
    }

    pub fn bbox(&self) -> Option<(Vec2, Vec2)> {
        bbox_of(&self.points)
    }
}

pub fn bbox_of(points: &[Vec2]) -> Option<(Vec2, Vec2)> {
    let first = points.first()?;
    let mut min = *first;
    let mut max = *first;
    for p in points {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    Some((min, max))
}

/// A single physical piece of material (panel, divider, lid...).
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    pub paths: Vec<Path>,
    /// The top edge of this part is a straight line; the layout engine can
    /// mirror-butt two such parts for a single shared cut.
    pub flat_top: bool,
}

impl Part {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), paths: Vec::new(), flat_top: false }
    }

    /// Mirror vertically about y = 0.
    pub fn mirror_y(&mut self) {
        for path in &mut self.paths {
            for p in &mut path.points {
                p.y = -p.y;
            }
        }
    }

    pub fn translate(&mut self, d: Vec2) {
        for p in &mut self.paths {
            p.translate(d);
        }
    }

    pub fn bbox(&self) -> Option<(Vec2, Vec2)> {
        let mut acc: Option<(Vec2, Vec2)> = None;
        for path in &self.paths {
            if let Some((mn, mx)) = path.bbox() {
                acc = Some(match acc {
                    None => (mn, mx),
                    Some((amn, amx)) => (
                        Vec2::new(amn.x.min(mn.x), amn.y.min(mn.y)),
                        Vec2::new(amx.x.max(mx.x), amx.y.max(mx.y)),
                    ),
                });
            }
        }
        acc
    }

    pub fn width(&self) -> f64 {
        self.bbox().map(|(a, b)| b.x - a.x).unwrap_or(0.0)
    }
    pub fn height(&self) -> f64 {
        self.bbox().map(|(a, b)| b.y - a.y).unwrap_or(0.0)
    }
}

/// A full sheet layout ready for export.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub parts: Vec<Part>,
}

impl Sheet {
    #[allow(dead_code)]
    pub fn bbox(&self) -> Option<(Vec2, Vec2)> {
        let mut acc: Option<(Vec2, Vec2)> = None;
        for part in &self.parts {
            if let Some((mn, mx)) = part.bbox() {
                acc = Some(match acc {
                    None => (mn, mx),
                    Some((amn, amx)) => (
                        Vec2::new(amn.x.min(mn.x), amn.y.min(mn.y)),
                        Vec2::new(amx.x.max(mx.x), amx.y.max(mx.y)),
                    ),
                });
            }
        }
        acc
    }

    pub fn all_paths(&self) -> impl Iterator<Item = &Path> {
        self.parts.iter().flat_map(|p| p.paths.iter())
    }
}
