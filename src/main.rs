mod app;
mod config;
mod designs;
mod export;
mod geometry;
mod joints;
mod optimize;
mod term;

use designs::{build, BoxParams};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = config::load();

    // Headless mode: `boxes.rs --export svg|dxf|both [--out stem]`
    if args.iter().any(|a| a == "--export") {
        let mut params = BoxParams::default();
        let mat = config::apply_defaults(&cfg, &mut params);
        let _ = mat;
        let what = arg_value(&args, "--export").unwrap_or_else(|| "both".into());
        let stem = arg_value(&args, "--out").unwrap_or_else(|| cfg.file_stem.clone());
        let sheet = optimize::layout(build(&params).parts, params.spacing);
        let paths = optimize::optimize(&sheet);
        std::fs::create_dir_all(&cfg.output_dir)?;
        if what == "svg" || what == "both" {
            let p = cfg.output_dir.join(format!("{stem}.svg"));
            std::fs::write(&p, export::to_svg(&paths, &stem))?;
            println!("wrote {}", p.display());
        }
        if what == "dxf" || what == "both" {
            let p = cfg.output_dir.join(format!("{stem}.dxf"));
            std::fs::write(&p, export::to_dxf(&paths))?;
            println!("wrote {}", p.display());
        }
        let st = optimize::stats(&paths);
        println!(
            "{} paths, {:.0} mm of cuts, {} pierce points",
            st.paths, st.cut_len, st.pierce_points
        );
        return Ok(());
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "boxes.rs — laser-cut box generator TUI\n\n\
             usage: boxes.rs [--export svg|dxf|both] [--out STEM]\n\n\
             With no flags, starts the interactive TUI.\n\
             Config: config/materials.toml, config/defaults.toml\n\
             (or $BOXES_RS_CONFIG_DIR, or ~/.config/boxes.rs)."
        );
        return Ok(());
    }

    let tier = term::detect();
    let mut application = app::App::new(&cfg, tier);
    app::run(&mut application)
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .filter(|v| !v.starts_with("--"))
        .cloned()
}
