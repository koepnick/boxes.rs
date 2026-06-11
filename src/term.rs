//! Terminal integration: capability detection, OSC 52 clipboard, and a
//! pixel-perfect preview via the Kitty graphics protocol.
//!
//! Capability tiers:
//! * **Kitty** — full experience: graphics-protocol preview ('p'), OSC 52.
//! * **Modern fallback** (xterm-256color, ttyd/xterm.js "webtui", tmux...) —
//!   braille-canvas preview inside the TUI, OSC 52 clipboard.
//! * **Basic** — braille canvas only; clipboard falls back to xclip/wl-copy
//!   if present, else file save.

use crate::geometry::{bbox_of, Path};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use std::io::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermTier {
    Kitty,
    Modern,
    Basic,
}

impl TermTier {
    pub fn label(&self) -> &'static str {
        match self {
            TermTier::Kitty => "kitty (graphics protocol active)",
            TermTier::Modern => "modern terminal / webtui (braille preview, OSC 52)",
            TermTier::Basic => "basic terminal (braille preview)",
        }
    }
}

pub fn detect() -> TermTier {
    let term = std::env::var("TERM").unwrap_or_default();
    if term.contains("kitty") || std::env::var("KITTY_WINDOW_ID").is_ok() {
        return TermTier::Kitty;
    }
    if term.contains("256color")
        || term.contains("xterm")
        || std::env::var("WT_SESSION").is_ok()
        || std::env::var("TMUX").is_ok()
        || term.contains("alacritty")
        || term.contains("wezterm")
    {
        return TermTier::Modern;
    }
    TermTier::Basic
}

/// Copy text to the system clipboard.
/// 1. OSC 52 (works in kitty, xterm.js/ttyd web TUIs, wezterm, tmux 3.3+).
/// 2. Fallback: `wl-copy` / `xclip` if installed.
pub fn clipboard_copy(text: &str) -> std::io::Result<&'static str> {
    // Try native helpers first when present — more reliable size-wise.
    for (cmd, args) in [
        ("wl-copy", vec![]),
        ("xclip", vec!["-selection", "clipboard"]),
    ] {
        if let Ok(mut child) = std::process::Command::new(cmd)
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            if let Some(stdin) = child.stdin.as_mut() {
                if stdin.write_all(text.as_bytes()).is_ok() && child.wait().map(|s| s.success()).unwrap_or(false) {
                    return Ok("system clipboard");
                }
            }
            let _ = child.kill();
        }
    }
    // OSC 52 — emitted straight to the tty so it passes through SSH/web.
    let payload = B64.encode(text.as_bytes());
    let mut out = std::io::stdout().lock();
    write!(out, "\x1b]52;c;{}\x07", payload)?;
    out.flush()?;
    Ok("clipboard via OSC 52")
}

/// Rasterise paths into an RGBA buffer and display it with the Kitty
/// graphics protocol (format 32 = raw RGBA, chunked base64).
pub fn kitty_show(paths: &[Path], px_w: usize, px_h: usize) -> std::io::Result<()> {
    let mut mn = crate::geometry::Vec2::new(f64::MAX, f64::MAX);
    let mut mx = crate::geometry::Vec2::new(f64::MIN, f64::MIN);
    for p in paths {
        if let Some((a, b)) = bbox_of(&p.points) {
            mn.x = mn.x.min(a.x);
            mn.y = mn.y.min(a.y);
            mx.x = mx.x.max(b.x);
            mx.y = mx.y.max(b.y);
        }
    }
    if mn.x > mx.x {
        return Ok(());
    }
    let pad = 12.0;
    let sx = (px_w as f64 - 2.0 * pad) / (mx.x - mn.x).max(1e-6);
    let sy = (px_h as f64 - 2.0 * pad) / (mx.y - mn.y).max(1e-6);
    let s = sx.min(sy);

    let mut buf = vec![0u8; px_w * px_h * 4];
    // dark background
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&[18, 18, 24, 255]);
    }
    let mut set = |x: i64, y: i64, rgba: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as usize) < px_w && (y as usize) < px_h {
            let i = (y as usize * px_w + x as usize) * 4;
            buf[i..i + 4].copy_from_slice(&rgba);
        }
    };
    let map = |p: crate::geometry::Vec2| -> (f64, f64) {
        (
            pad + (p.x - mn.x) * s,
            px_h as f64 - pad - (p.y - mn.y) * s, // flip Y
        )
    };
    for path in paths {
        let color = match path.kind {
            crate::geometry::CutKind::Cut => [255u8, 90, 80, 255],
            crate::geometry::CutKind::Engrave => [90, 160, 255, 255],
        };
        let n = path.points.len();
        if n < 2 {
            continue;
        }
        let last = if path.closed { n } else { n - 1 };
        for i in 0..last {
            let (x0, y0) = map(path.points[i]);
            let (x1, y1) = map(path.points[(i + 1) % n]);
            // simple DDA
            let steps = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as usize).max(1);
            for st in 0..=steps {
                let t = st as f64 / steps as f64;
                set(
                    (x0 + (x1 - x0) * t).round() as i64,
                    (y0 + (y1 - y0) * t).round() as i64,
                    color,
                );
            }
        }
    }

    let payload = B64.encode(&buf);
    let mut out = std::io::stdout().lock();
    // Clear any previous image, then transmit in 4k chunks.
    write!(out, "\x1b_Ga=d\x1b\\")?;
    let bytes = payload.as_bytes();
    let mut first = true;
    let mut i = 0;
    while i < bytes.len() {
        let end = (i + 4096).min(bytes.len());
        let more = if end < bytes.len() { 1 } else { 0 };
        if first {
            write!(
                out,
                "\x1b_Gf=32,s={},v={},a=T,t=d,m={};",
                px_w, px_h, more
            )?;
            first = false;
        } else {
            write!(out, "\x1b_Gm={};", more)?;
        }
        out.write_all(&bytes[i..end])?;
        write!(out, "\x1b\\")?;
        i = end;
    }
    out.flush()
}

/// Delete any image previously shown with `kitty_show`.
pub fn kitty_clear() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    write!(out, "\x1b_Ga=d\x1b\\")?;
    out.flush()
}
