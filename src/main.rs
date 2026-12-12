//! WayType — a native word processor.
#![allow(dead_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
#[cfg(debug_assertions)]
mod automation;
mod chart;
mod citations;
mod drawing;
mod editor;
mod equation;
mod filepick;
mod fonts;
mod io;
mod layout;
mod logo;
mod model;
mod raster;
mod render;
mod settings;
mod spell;
mod lm;
mod ai;
mod table_ops;
mod templates;
mod theme;
mod ui_canvas;
mod ui_chart;
mod ui_chrome;
mod ui_dialogs;
mod ui_drawing;
mod ui_home;
mod ui_panels;
mod ui_popup;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|a| a == "--write-logo").unwrap_or(false) {
        let out = args.get(1).cloned().unwrap_or_else(|| "assets/waytype.svg".into());
        std::fs::write(&out, logo::svg()).expect("write logo");
        return Ok(());
    }
    #[cfg(debug_assertions)]
    {
        if args.first().map(|a| a == "--convert").unwrap_or(false) && args.len() >= 3 {
            let d = io::open(std::path::Path::new(&args[1])).unwrap_or_else(|e| panic!("open: {e}"));
            let out = std::path::Path::new(&args[2]);
            if out.extension().map(|e| e == "pdf").unwrap_or(false) {
                let ctx = egui::Context::default();
                fonts::install(&ctx);
                let mut fo = ctx.run_ui(Default::default(), |_| {});
                fo.textures_delta.clear();
                let mut m = fonts::MeasureCache::default();
                let b = io::pdf::write(&d, &mut m, &ctx).unwrap_or_else(|e| panic!("pdf: {e}"));
                std::fs::write(out, b).unwrap();
            } else {
                io::save_headless(&d, out).unwrap_or_else(|e| panic!("save: {e}"));
            }
            return Ok(());
        }
        if args.first().map(|a| a == "--export-templates").unwrap_or(false) && args.len() >= 2 {
            for (i, t) in templates::TEMPLATES.iter().enumerate() {
                let d = templates::build_template(i);
                let p = std::path::Path::new(&args[1]).join(format!("{:02}_{}_{}.docx", i, t.name, t.variant).replace(' ', "_"));
                io::save_headless(&d, &p).unwrap_or_else(|e| panic!("save: {e}"));
            }
            return Ok(());
        }
    }
    let open = args.iter().find(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
    let (rgba, w, h) = logo::icon_rgba(128);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WayType")
            .with_app_id("waytype")
            .with_inner_size([1360.0, 880.0])
            .with_min_inner_size([320.0, 280.0])
            .with_icon(egui::IconData { rgba, width: w, height: h }),
        ..Default::default()
    };
    eframe::run_native("WayType", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, open)))))
}
