//! The interactive TUI.

use crate::config::{Config, Material};
use crate::designs::{build, BoxParams, Design};
use crate::export;
use crate::geometry::{CutKind, Path};
use crate::optimize;
use crate::term::{self, TermTier};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CLine};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;
use std::time::{Duration, Instant};

const FIELDS: [&str; 10] = [
    "Design",
    "Material",
    "Width (mm)",
    "Depth (mm)",
    "Height (mm)",
    "Finger width (mm)",
    "Kerf (mm)",
    "Dividers",
    "Hinge columns",
    "Part spacing (mm)",
];

pub struct App {
    pub params: BoxParams,
    pub materials: Vec<Material>,
    pub mat_idx: usize,
    pub selected: usize,
    pub tier: TermTier,
    pub status: String,
    pub editing: Option<String>,
    pub paths: Vec<Path>,
    pub stats: optimize::OptStats,
    pub output_dir: std::path::PathBuf,
    pub file_stem: String,
    pub kitty_preview: bool,
    pub dirty: bool,
}

impl App {
    pub fn new(cfg: &Config, tier: TermTier) -> Self {
        let mut params = BoxParams::default();
        let mat_idx = crate::config::apply_defaults(cfg, &mut params);
        let mut app = Self {
            params,
            materials: cfg.materials.clone(),
            mat_idx,
            selected: 0,
            tier,
            status: format!("ready — terminal: {}", tier.label()),
            editing: None,
            paths: Vec::new(),
            stats: optimize::OptStats { paths: 0, cut_len: 0.0, pierce_points: 0 },
            output_dir: cfg.output_dir.clone(),
            file_stem: cfg.file_stem.clone(),
            kitty_preview: false,
            dirty: true,
        };
        app.rebuild();
        app
    }

    pub fn rebuild(&mut self) {
        self.clamp();
        let sheet = optimize::layout(build(&self.params).parts, self.params.spacing);
        self.paths = optimize::optimize(&sheet);
        self.stats = optimize::stats(&self.paths);
        self.dirty = true;
    }

    fn clamp(&mut self) {
        let p = &mut self.params;
        p.width = p.width.clamp(20.0, 1200.0);
        p.depth = p.depth.clamp(20.0, 1200.0);
        p.height = p.height.clamp(10.0, 1200.0);
        p.thickness = p.thickness.clamp(0.5, 25.0);
        p.kerf = p.kerf.clamp(0.0, 1.0);
        p.finger = p.finger.clamp(3.0, p.width.min(p.depth) / 3.0);
        p.dividers = p.dividers.clamp(1, 12);
        p.hinge_columns = p.hinge_columns.clamp(4, 60);
        p.spacing = p.spacing.clamp(0.0, 20.0);
    }

    fn adjust(&mut self, dir: f64, big: bool) {
        let step = if big { 10.0 } else { 1.0 };
        match self.selected {
            0 => {
                let cur = match self.params.design {
                    Design::ClosedBox => 0i32,
                    Design::OpenTray => 1,
                    Design::DividedTray => 2,
                    Design::HingedBox => 3,
                };
                self.params.design =
                    Design::from_index((cur + dir as i32 + 4).rem_euclid(4) as usize);
            }
            1 => {
                let n = self.materials.len().max(1) as i32;
                self.mat_idx = ((self.mat_idx as i32 + dir as i32 + n) % n) as usize;
                if let Some(m) = self.materials.get(self.mat_idx) {
                    self.params.thickness = m.thickness;
                    self.params.kerf = m.kerf;
                }
            }
            2 => self.params.width += dir * step,
            3 => self.params.depth += dir * step,
            4 => self.params.height += dir * step,
            5 => self.params.finger += dir * if big { 2.0 } else { 0.5 },
            6 => self.params.kerf += dir * 0.01 * if big { 5.0 } else { 1.0 },
            7 => {
                self.params.dividers =
                    (self.params.dividers as i64 + dir as i64).clamp(1, 12) as u32
            }
            8 => {
                self.params.hinge_columns =
                    (self.params.hinge_columns as i64 + dir as i64 * if big { 4 } else { 1 })
                        .clamp(4, 60) as u32
            }
            9 => self.params.spacing += dir * if big { 2.0 } else { 0.5 },
            _ => {}
        }
        self.rebuild();
    }

    fn field_value(&self, i: usize) -> String {
        let p = &self.params;
        match i {
            0 => p.design.name().into(),
            1 => self
                .materials
                .get(self.mat_idx)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| "custom".into()),
            2 => format!("{:.1}", p.width),
            3 => format!("{:.1}", p.depth),
            4 => format!("{:.1}", p.height),
            5 => format!("{:.1}", p.finger),
            6 => format!("{:.2}", p.kerf),
            7 => p.dividers.to_string(),
            8 => p.hinge_columns.to_string(),
            9 => {
                if p.spacing <= 1e-9 {
                    "0 (shared edges!)".into()
                } else {
                    format!("{:.1}", p.spacing)
                }
            }
            _ => String::new(),
        }
    }

    fn commit_edit(&mut self) {
        if let Some(text) = self.editing.take() {
            if let Ok(v) = text.trim().parse::<f64>() {
                match self.selected {
                    2 => self.params.width = v,
                    3 => self.params.depth = v,
                    4 => self.params.height = v,
                    5 => self.params.finger = v,
                    6 => self.params.kerf = v,
                    7 => self.params.dividers = v.max(1.0) as u32,
                    8 => self.params.hinge_columns = v.max(4.0) as u32,
                    9 => self.params.spacing = v.max(0.0),
                    _ => {}
                }
                self.rebuild();
            } else {
                self.status = "not a number — edit cancelled".into();
            }
        }
    }

    fn svg(&self) -> String {
        export::to_svg(
            &self.paths,
            &format!("boxes.rs — {}", self.params.design.name()),
        )
    }

    fn save(&mut self, ext: &str) {
        let _ = std::fs::create_dir_all(&self.output_dir);
        let path = self.output_dir.join(format!("{}.{}", self.file_stem, ext));
        let data = match ext {
            "svg" => self.svg(),
            _ => export::to_dxf(&self.paths),
        };
        match std::fs::write(&path, data) {
            Ok(()) => self.status = format!("saved {}", path.display()),
            Err(e) => self.status = format!("save failed: {e}"),
        }
    }
}

pub fn run(app: &mut App) -> anyhow::Result<()> {
    use crossterm::terminal::{
        disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
    };
    use crossterm::ExecutableCommand;
    enable_raw_mode()?;
    std::io::stdout().execute(EnterAlternateScreen)?;
    let backend = ratatui::backend::CrosstermBackend::new(std::io::stdout());
    let mut terminal = ratatui::Terminal::new(backend)?;
    let res = event_loop(&mut terminal, app);
    std::io::stdout().execute(LeaveAlternateScreen)?;
    disable_raw_mode()?;
    if app.tier == TermTier::Kitty {
        let _ = term::kitty_clear();
    }
    res
}

fn event_loop(
    terminal: &mut ratatui::Terminal<impl ratatui::backend::Backend>,
    app: &mut App,
) -> anyhow::Result<()> {
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    loop {
        if app.dirty || last_draw.elapsed() > Duration::from_millis(500) {
            terminal.draw(|f| draw(f, app))?;
            app.dirty = false;
            last_draw = Instant::now();
            if app.kitty_preview && app.tier == TermTier::Kitty {
                // Overlay a hi-res render on top of the TUI (kitty only).
                let _ = term::kitty_show(&app.paths, 900, 600);
            }
        }
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            app.dirty = true;
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        // numeric entry mode
        if app.editing.is_some() {
            match key.code {
                KeyCode::Enter => app.commit_edit(),
                KeyCode::Esc => {
                    app.editing = None;
                    app.status = "edit cancelled".into();
                }
                KeyCode::Backspace => {
                    if let Some(e) = &mut app.editing {
                        e.pop();
                    }
                }
                KeyCode::Char(c) if c.is_ascii_digit() || c == '.' => {
                    if let Some(e) = &mut app.editing {
                        e.push(c);
                    }
                }
                _ => {}
            }
            app.dirty = true;
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Ok(())
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.selected = (app.selected + FIELDS.len() - 1) % FIELDS.len();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.selected = (app.selected + 1) % FIELDS.len();
            }
            KeyCode::Left | KeyCode::Char('h') => {
                app.adjust(-1.0, key.modifiers.contains(KeyModifiers::SHIFT))
            }
            KeyCode::Right | KeyCode::Char('l') => {
                app.adjust(1.0, key.modifiers.contains(KeyModifiers::SHIFT))
            }
            KeyCode::Char('H') => app.adjust(-1.0, true),
            KeyCode::Char('L') => app.adjust(1.0, true),
            KeyCode::Enter => {
                if app.selected >= 2 {
                    app.editing = Some(String::new());
                    app.status = "type a value, Enter to apply, Esc to cancel".into();
                }
            }
            KeyCode::Char('d') => {
                app.selected = 0;
                app.adjust(1.0, false);
            }
            KeyCode::Char('m') => {
                app.selected = 1;
                app.adjust(1.0, false);
            }
            KeyCode::Char('v') => {
                app.params.hex_vents = !app.params.hex_vents;
                app.rebuild();
                app.status = format!(
                    "hex vents {}",
                    if app.params.hex_vents { "on" } else { "off" }
                );
            }
            KeyCode::Char('s') => app.save("svg"),
            KeyCode::Char('x') => app.save("dxf"),
            KeyCode::Char('c') => {
                let svg = app.svg();
                match term::clipboard_copy(&svg) {
                    Ok(via) => app.status = format!("SVG ({} bytes) copied — {}", svg.len(), via),
                    Err(e) => app.status = format!("clipboard failed: {e}"),
                }
            }
            KeyCode::Char('p') => {
                if app.tier == TermTier::Kitty {
                    app.kitty_preview = !app.kitty_preview;
                    if !app.kitty_preview {
                        let _ = term::kitty_clear();
                    }
                    app.status = format!(
                        "kitty hi-res preview {}",
                        if app.kitty_preview { "on" } else { "off" }
                    );
                } else {
                    app.status =
                        "hi-res preview needs kitty — braille preview is already live".into();
                }
            }
            _ => {}
        }
        app.dirty = true;
    }
}

fn draw(f: &mut Frame, app: &mut App) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(3)])
        .split(f.size());
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(36), Constraint::Min(30)])
        .split(outer[0]);

    draw_params(f, app, cols[0]);
    draw_preview(f, app, cols[1]);
    draw_status(f, app, outer[1]);
}

fn draw_params(f: &mut Frame, app: &App, area: Rect) {
    let mut items: Vec<ListItem> = Vec::new();
    for (i, name) in FIELDS.iter().enumerate() {
        let selected = i == app.selected;
        let value = if selected && app.editing.is_some() {
            format!("{}_", app.editing.clone().unwrap_or_default())
        } else {
            app.field_value(i)
        };
        let style = if selected {
            Style::default().fg(Color::Black).bg(Color::Yellow)
        } else {
            Style::default()
        };
        items.push(ListItem::new(Line::from(vec![
            Span::styled(format!("{:<18}", name), style),
            Span::styled(value, style.add_modifier(Modifier::BOLD)),
        ])));
    }
    items.push(ListItem::new(""));
    items.push(ListItem::new(Span::styled(
        format!("vents [v]: {}", if app.params.hex_vents { "on" } else { "off" }),
        Style::default().fg(Color::DarkGray),
    )));
    items.push(ListItem::new(Span::styled(
        format!(
            "paths {}  cut {:.0} mm",
            app.stats.paths, app.stats.cut_len
        ),
        Style::default().fg(Color::DarkGray),
    )));
    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" parameters ")
            .border_style(Style::default().fg(Color::Yellow)),
    );
    f.render_widget(list, area);
}

fn draw_preview(f: &mut Frame, app: &App, area: Rect) {
    let (mut mn, mut mx) = (
        crate::geometry::Vec2::new(f64::MAX, f64::MAX),
        crate::geometry::Vec2::new(f64::MIN, f64::MIN),
    );
    for p in &app.paths {
        if let Some((a, b)) = crate::geometry::bbox_of(&p.points) {
            mn.x = mn.x.min(a.x);
            mn.y = mn.y.min(a.y);
            mx.x = mx.x.max(b.x);
            mx.y = mx.y.max(b.y);
        }
    }
    if mn.x > mx.x {
        mn = crate::geometry::Vec2::new(0.0, 0.0);
        mx = crate::geometry::Vec2::new(1.0, 1.0);
    }
    let pad_x = (mx.x - mn.x) * 0.05 + 1.0;
    let pad_y = (mx.y - mn.y) * 0.05 + 1.0;
    let title = format!(
        " preview — {} ({:.0}×{:.0} mm sheet) ",
        app.params.design.name(),
        mx.x - mn.x,
        mx.y - mn.y
    );
    let paths = app.paths.clone();
    let canvas = Canvas::default()
        .block(Block::default().borders(Borders::ALL).title(title))
        .marker(Marker::Braille)
        .x_bounds([mn.x - pad_x, mx.x + pad_x])
        .y_bounds([mn.y - pad_y, mx.y + pad_y])
        .paint(move |ctx| {
            for p in &paths {
                let color = match p.kind {
                    CutKind::Cut => Color::LightRed,
                    CutKind::Engrave => Color::LightBlue,
                };
                let n = p.points.len();
                let last = if p.closed { n } else { n.saturating_sub(1) };
                for i in 0..last {
                    let a = p.points[i];
                    let b = p.points[(i + 1) % n];
                    ctx.draw(&CLine { x1: a.x, y1: a.y, x2: b.x, y2: b.y, color });
                }
            }
        });
    f.render_widget(canvas, area);
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let keys = "↑↓ select  ←→ adjust (shift=×10)  ⏎ type value  d design  m material  v vents  s save SVG  x save DXF  c copy  p kitty preview  q quit";
    let text = vec![Line::from(vec![
        Span::styled(&app.status, Style::default().fg(Color::Green)),
        Span::raw("  |  "),
        Span::styled(keys, Style::default().fg(Color::DarkGray)),
    ])];
    let para = Paragraph::new(text)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(para, area);
}
