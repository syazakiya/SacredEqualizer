#![windows_subsystem = "windows"]

mod apo;
mod app;
mod art;
mod cable;
mod controls;
mod limiter;
mod media;
mod meter;
mod mix;
mod output;
mod platform;
mod player;
mod routing;
mod settings;
mod spectrum;
mod tray;
mod update;

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == platform::INSTALL_MODULE {
        std::process::exit(i32::from(platform::install_module().is_err()));
    }
    let preview = app::Preview::parse(&args);
    let _instance = if preview.is_none() {
        let Some(lock) = platform::single_instance(args.len() == 1 && args[0] == "--after-update")
        else {
            return Ok(());
        };
        Some(lock)
    } else {
        None
    };
    let icon = image::load_from_memory(include_bytes!("../app.ico"))
        .expect("app.ico")
        .into_rgba8();
    let icon = egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(platform::window_size())
            .with_icon(icon.clone())
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_drag_and_drop(true),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        platform::TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::Studio::new(&cc.egui_ctx, icon, preview)))),
    )
}
