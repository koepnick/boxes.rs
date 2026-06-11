//! TOML configuration. Variable data lives in discrete files:
//! * `config/materials.toml` — material presets (thickness + kerf).
//! * `config/defaults.toml`  — startup parameters and export preferences.
//!
//! Search order: `$BOXES_RS_CONFIG_DIR`, `./config`, `~/.config/boxes.rs`.

use crate::designs::{BoxParams, Design};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct Material {
    pub name: String,
    pub thickness: f64,
    pub kerf: f64,
}

#[derive(Debug, Clone, Deserialize)]
struct MaterialsFile {
    #[serde(default)]
    material: Vec<Material>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Defaults {
    #[serde(default)]
    pub design: Option<String>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub depth: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub finger_width: Option<f64>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub spacing: Option<f64>,
    #[serde(default)]
    pub dividers: Option<u32>,
    #[serde(default)]
    pub hinge_columns: Option<u32>,
    #[serde(default)]
    pub hex_vents: Option<bool>,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub file_stem: Option<String>,
}

pub struct Config {
    pub materials: Vec<Material>,
    pub defaults: Defaults,
    pub output_dir: PathBuf,
    pub file_stem: String,
}

fn config_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(d) = std::env::var("BOXES_RS_CONFIG_DIR") {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(PathBuf::from("config"));
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".config/boxes.rs"));
    }
    dirs
}

fn read_first(name: &str) -> Option<String> {
    for dir in config_dirs() {
        let path = dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&path) {
            return Some(text);
        }
    }
    None
}

pub fn load() -> Config {
    let materials = read_first("materials.toml")
        .and_then(|t| toml::from_str::<MaterialsFile>(&t).ok())
        .map(|f| f.material)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            vec![
                Material { name: "Plywood 3mm".into(), thickness: 3.0, kerf: 0.15 },
                Material { name: "MDF 3mm".into(), thickness: 3.0, kerf: 0.18 },
                Material { name: "Acrylic 3mm".into(), thickness: 3.0, kerf: 0.10 },
            ]
        });
    let defaults = read_first("defaults.toml")
        .and_then(|t| toml::from_str::<Defaults>(&t).ok())
        .unwrap_or_default();
    let output_dir = PathBuf::from(defaults.output_dir.clone().unwrap_or_else(|| ".".into()));
    let file_stem = defaults.file_stem.clone().unwrap_or_else(|| "boxes.rs".into());
    Config { materials, defaults, output_dir, file_stem }
}

pub fn apply_defaults(cfg: &Config, params: &mut BoxParams) -> usize {
    let d = &cfg.defaults;
    if let Some(name) = &d.design {
        let lower = name.to_lowercase();
        params.design = if lower.contains("closed") {
            Design::ClosedBox
        } else if lower.contains("divid") {
            Design::DividedTray
        } else if lower.contains("hinge") {
            Design::HingedBox
        } else {
            Design::OpenTray
        };
    }
    if let Some(v) = d.width {
        params.width = v;
    }
    if let Some(v) = d.depth {
        params.depth = v;
    }
    if let Some(v) = d.height {
        params.height = v;
    }
    if let Some(v) = d.finger_width {
        params.finger = v;
    }
    if let Some(v) = d.spacing {
        params.spacing = v;
    }
    if let Some(v) = d.dividers {
        params.dividers = v;
    }
    if let Some(v) = d.hinge_columns {
        params.hinge_columns = v;
    }
    if let Some(v) = d.hex_vents {
        params.hex_vents = v;
    }
    // material preset
    let mut mat_idx = 0;
    if let Some(name) = &d.material {
        if let Some(i) = cfg
            .materials
            .iter()
            .position(|m| m.name.to_lowercase().contains(&name.to_lowercase()))
        {
            mat_idx = i;
        }
    }
    if let Some(m) = cfg.materials.get(mat_idx) {
        params.thickness = m.thickness;
        params.kerf = m.kerf;
    }
    mat_idx
}
