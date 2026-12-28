use adw::prelude::*;

mod assets;
mod backend;
mod cache;
mod dots;
mod home;
mod jellyfin;
mod measure;
mod media;
mod playback;
mod poster;
mod profile_change;
mod search;
mod settings;
use screenroom_linux::{catalog, paging, playback_state, presentation, state};

fn load_theme() {
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("theme.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// GTK's Vulkan renderer copies 10-bit video on the CPU with Intel graphics, which
/// drops most 4K frames. OpenGL keeps it on the GPU.
fn prefer_opengl() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: called first in main, before any other thread exists.
        unsafe { std::env::set_var("GSK_RENDERER", "gl") };
    }
}

fn main() -> gtk::glib::ExitCode {
    prefer_opengl();
    match measure::options(std::env::args().skip(1)) {
        Some(Ok(options)) => return measure::run(options),
        Some(Err(usage)) => {
            eprintln!("{usage}");
            return gtk::glib::ExitCode::from(2);
        }
        None => {}
    }
    if !cfg!(debug_assertions) {
        screenroom_client_core::initialize_client_telemetry(
            "linux".into(),
            option_env!("SCREENROOM_TELEMETRY_ENVIRONMENT")
                .unwrap_or("production")
                .into(),
        );
    }
    let app = adw::Application::builder()
        .application_id("tv.screenroom")
        .build();

    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        load_theme();
        // Opening decoders takes a moment, so it is done before anyone presses Play.
        std::thread::spawn(|| media::init().map(|()| media::capabilities()));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Screenroom")
            .default_width(1100)
            .default_height(720)
            .content(&home::account::start())
            .build();
        window.present();
        window.maximize();
    });

    app.run()
}
