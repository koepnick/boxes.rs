//! Exporters: SVG (mm units, hairline strokes) and DXF (ASCII R12,
//! POLYLINE entities on CUT / ENGRAVE layers).

use crate::geometry::{bbox_of, CutKind, Path, Vec2};
use std::fmt::Write as _;

fn overall_bbox(paths: &[Path]) -> (Vec2, Vec2) {
    let mut mn = Vec2::new(f64::MAX, f64::MAX);
    let mut mx = Vec2::new(f64::MIN, f64::MIN);
    for p in paths {
        if let Some((a, b)) = bbox_of(&p.points) {
            mn.x = mn.x.min(a.x);
            mn.y = mn.y.min(a.y);
            mx.x = mx.x.max(b.x);
            mx.y = mx.y.max(b.y);
        }
    }
    if mn.x > mx.x {
        (Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0))
    } else {
        (mn, mx)
    }
}

fn fmt(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() { "0".into() } else { s.into() }
}

/// SVG with real-world mm units. Cut paths red, engraves blue (LightBurn /
/// most laser suites map colours to layers automatically).
pub fn to_svg(paths: &[Path], title: &str) -> String {
    let margin = 2.0;
    let (mn, mx) = overall_bbox(paths);
    let w = mx.x - mn.x + 2.0 * margin;
    let h = mx.y - mn.y + 2.0 * margin;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">",
        w = fmt(w),
        h = fmt(h)
    );
    let _ = writeln!(s, "  <title>{}</title>", title);
    for p in paths {
        if p.points.len() < 2 {
            continue;
        }
        let color = match p.kind {
            CutKind::Cut => "#ff0000",
            CutKind::Engrave => "#0000ff",
        };
        let mut d = String::new();
        for (i, pt) in p.points.iter().enumerate() {
            // flip Y: SVG is Y-down
            let x = pt.x - mn.x + margin;
            let y = h - (pt.y - mn.y + margin);
            let _ = write!(d, "{}{} {}", if i == 0 { "M" } else { " L" }, fmt(x), fmt(y));
        }
        if p.closed {
            d.push_str(" Z");
        }
        let _ = writeln!(
            s,
            "  <path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"0.1\"/>"
        );
    }
    s.push_str("</svg>\n");
    s
}

/// Minimal AutoCAD R12 (AC1009) ASCII DXF with POLYLINE/VERTEX entities.
/// Units are mm ($INSUNITS = 4). Widely accepted by laser software.
pub fn to_dxf(paths: &[Path]) -> String {
    let mut s = String::new();
    let put = |s: &mut String, code: i32, val: &str| {
        let _ = writeln!(s, "{}\n{}", code, val);
    };
    // HEADER
    put(&mut s, 0, "SECTION");
    put(&mut s, 2, "HEADER");
    put(&mut s, 9, "$ACADVER");
    put(&mut s, 1, "AC1009");
    put(&mut s, 9, "$INSUNITS");
    put(&mut s, 70, "4");
    put(&mut s, 0, "ENDSEC");
    // TABLES: layers
    put(&mut s, 0, "SECTION");
    put(&mut s, 2, "TABLES");
    put(&mut s, 0, "TABLE");
    put(&mut s, 2, "LAYER");
    put(&mut s, 70, "2");
    for (name, color) in [("CUT", "1"), ("ENGRAVE", "5")] {
        put(&mut s, 0, "LAYER");
        put(&mut s, 2, name);
        put(&mut s, 70, "0");
        put(&mut s, 62, color);
        put(&mut s, 6, "CONTINUOUS");
    }
    put(&mut s, 0, "ENDTAB");
    put(&mut s, 0, "ENDSEC");
    // ENTITIES
    put(&mut s, 0, "SECTION");
    put(&mut s, 2, "ENTITIES");
    for p in paths {
        if p.points.len() < 2 {
            continue;
        }
        let layer = match p.kind {
            CutKind::Cut => "CUT",
            CutKind::Engrave => "ENGRAVE",
        };
        put(&mut s, 0, "POLYLINE");
        put(&mut s, 8, layer);
        put(&mut s, 66, "1");
        put(&mut s, 70, if p.closed { "1" } else { "0" });
        for pt in &p.points {
            put(&mut s, 0, "VERTEX");
            put(&mut s, 8, layer);
            put(&mut s, 10, &fmt(pt.x));
            put(&mut s, 20, &fmt(pt.y));
        }
        put(&mut s, 0, "SEQEND");
    }
    put(&mut s, 0, "ENDSEC");
    put(&mut s, 0, "EOF");
    s
}
