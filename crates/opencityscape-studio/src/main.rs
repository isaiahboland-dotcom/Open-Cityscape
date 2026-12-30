#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod engine_launch;
mod inspectors;
mod mdl_viewport;
mod tools;
mod vfs;
mod wld_inspector;
mod wld_viewport;

use std::any::Any;
use std::panic::Location;
use std::path::PathBuf;
use std::process::ExitCode;

use app::StudioApp;
use eframe::egui;

fn show_fatal_error(title: &str, details: &str) {
    eprintln!("{title}: {details}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(details)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

fn format_panic_message(payload: &(dyn Any + Send), location: Option<&Location<'_>>) -> String {
    let reason = if let Some(msg) = payload.downcast_ref::<&str>() {
        *msg
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        msg.as_str()
    } else {
        "Unknown panic payload"
    };

    match location {
        Some(loc) => format!(
            "OpenCityscape Studio encountered an unexpected error and must close.\n\n{reason}\n\nat {}:{}:{}",
            loc.file(),
            loc.line(),
            loc.column()
        ),
        None => format!(
            "OpenCityscape Studio encountered an unexpected error and must close.\n\n{reason}"
        ),
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        default_hook(panic_info);
        let message = format_panic_message(panic_info.payload(), panic_info.location());
        show_fatal_error("OpenCityscape Studio — Fatal Error", &message);
    }));
}

#[cfg(target_os = "windows")]
fn windows_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    eframe::egui_wgpu::WgpuConfiguration {
        supported_backends: eframe::wgpu::util::backend_bits_from_env()
            .unwrap_or(eframe::wgpu::Backends::PRIMARY | eframe::wgpu::Backends::GL),
        // In wgpu-core 22.1.0, LowPower (and HighPerformance) fall back through
        // VirtualGpu and Cpu/WARP adapters when no hardware GPU is available.
        power_preference: eframe::wgpu::util::power_preference_from_env()
            .unwrap_or(eframe::wgpu::PowerPreference::LowPower),
        device_descriptor: std::sync::Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("opencityscape-studio wgpu device"),
            required_features: eframe::wgpu::Features::default(),
            required_limits: eframe::wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            memory_hints: eframe::wgpu::MemoryHints::default(),
        }),
        ..Default::default()
    }
}

fn parse_game_dir_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--game-dir" {
            return args.next().map(PathBuf::from);
        } else if let Some(val) = arg.strip_prefix("--game-dir=") {
            return Some(PathBuf::from(val));
        }
    }
    None
}

fn main() -> ExitCode {
    install_panic_hook();

    let initial_dir = parse_game_dir_arg();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenCityscape Studio")
            .with_inner_size([1280.0, 800.0]),
        #[cfg(target_os = "windows")]
        wgpu_options: windows_wgpu_options(),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "OpenCityscape Studio",
        options,
        Box::new(move |_cc| Ok(Box::new(StudioApp::new(initial_dir)))),
    ) {
        show_fatal_error(
            "OpenCityscape Studio — Startup Error",
            &format!("Failed to start OpenCityscape Studio:\n\n{err}"),
        );
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::format_panic_message;

    #[test]
    fn formats_str_panic_payload() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("graphics init failed");
        let msg = format_panic_message(payload.as_ref(), None);
        assert!(msg.contains("graphics init failed"));
    }

    #[test]
    fn formats_string_panic_payload() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(String::from("adapter not found"));
        let msg = format_panic_message(payload.as_ref(), None);
        assert!(msg.contains("adapter not found"));
    }

    #[test]
    fn formats_unknown_panic_payload() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(42_u32);
        let msg = format_panic_message(payload.as_ref(), None);
        assert!(msg.contains("Unknown panic payload"));
    }
}
