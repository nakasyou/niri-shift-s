mod capture;
mod niri;
mod ui;

use gtk4::prelude::*;
use gtk4::Application;
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let output_info = match niri::get_focused_output() {
        Ok(info) => info,
        Err(err) => {
            capture::notify("niri-shift-s", &err, "dialog-error");
            eprintln!("niri-shift-s: {err}");
            return ExitCode::FAILURE;
        }
    };

    let app = Application::builder()
        .application_id("dev.nakasyou.niri-shift-s")
        .build();

    let output_info = std::cell::RefCell::new(Some(output_info));

    app.connect_activate(move |app| {
        if let Some(info) = output_info.borrow_mut().take() {
            ui::build_overlay(app, info, None);
        }
    });

    if app.run() == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
