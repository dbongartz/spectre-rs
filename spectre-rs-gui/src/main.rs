//! A desktop app that derives Spectre site passwords as you type.

mod app;
mod clipboard;
mod derive;
mod fonts;
mod form;
mod result;
mod sites;
mod state;
mod theme;
mod widgets;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[cfg(all(feature = "dev-inspection", not(debug_assertions)))]
compile_error!("the dev-inspection feature is only available in debug builds");

const APP_TITLE: &str = "Spectre Password Manager";
const APP_ID: &str = "spectre-rs-gui";

const USAGE: &str = "\
Usage: spectre-rs-gui [--import-sites <FILE>]

  --import-sites <FILE>  Remember the sites in a .mpjson file exported by another Spectre app,
                         then exit
  --version              Print version";

fn main() -> ExitCode {
    env_logger::init();

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|arg| arg.to_str().unwrap_or("")).collect();
    let result = match args[..] {
        [] => run_app().map_err(Into::into),
        ["--import-sites", _] => {
            // Not the lossy form from above, in case the path isn't valid UTF-8.
            import_sites(Path::new(&std::env::args_os().nth(2).unwrap_or_default()))
        }
        ["--version"] => {
            println!("spectre-rs-gui {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Where the remembered sites are kept, next to eframe's own file.
fn sites_path() -> Option<PathBuf> {
    Some(eframe::storage_dir(APP_ID)?.join("sites.json"))
}

/// Adds the sites of an export to the remembered ones. Those already there stay as they are.
fn import_sites(file: &Path) -> Result<(), Box<dyn Error>> {
    let import = sites::parse_export(&std::fs::read(file)?)
        .map_err(|error| format!("{} is not a Spectre export: {error}", file.display()))?;
    let (mut remembered, loaded) = sites::SiteList::load(sites_path());
    loaded.map_err(|error| format!("Couldn't read your remembered sites: {error}"))?;

    let added = remembered.add_new(import.sites)?;
    println!("Added {added} sites.");
    if !import.skipped.is_empty() {
        println!("Skipped these, because this app would generate a different password for them:");
        for name in import.skipped {
            println!("  {name}");
        }
    }
    Ok(())
}

fn run_app() -> eframe::Result {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_icon(app_icon())
            // In points, at a zoom of 1. `App::keep_window_size` corrects it on the first frame.
            .with_inner_size(theme::WINDOW_SIZE)
            .with_resizable(false),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        native_options,
        Box::new(|cc| {
            #[cfg(feature = "dev-inspection")]
            attach_inspection(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc)))
        }),
    )
}

fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/spectre-rs-gui.png"))
        .expect("embedded application icon must be a valid PNG")
}

/// Serves the UI to `egui-mcp` and similar tools when `SPECTRE_UI_INSPECTION` is set.
#[cfg(feature = "dev-inspection")]
fn attach_inspection(ctx: &egui::Context) {
    let enabled = std::env::var("SPECTRE_UI_INSPECTION")
        .ok()
        .is_some_and(|value| {
            let value = value.trim();
            !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
        });

    if enabled {
        ctx.add_plugin(egui_inspection::InspectionPlugin::new(Some(
            APP_TITLE.to_owned(),
        )));
        match egui_inspection::serve(ctx, "127.0.0.1:5719") {
            Ok(()) => log::info!("egui inspection listening on 127.0.0.1:5719"),
            Err(error) => log::warn!("failed to start egui inspection: {error}"),
        }
    }
}
