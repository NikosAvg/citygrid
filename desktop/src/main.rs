//! The desktop app: the engine plus a window. No network port is opened; the
//! page talks to the engine through a private `citygrid://` scheme.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use citygrid::{Engine, Options};
use tauri::{http, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let engine: std::sync::Arc<std::sync::OnceLock<Engine>> = Default::default();
    let served = engine.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol("citygrid", move |_context, request| {
            let engine = served.wait();
            let answer = if request.method() == http::Method::POST {
                engine.post(request.uri().path(), request.body())
            } else {
                engine.handle(request.uri().path_and_query().map_or("/", |p| p.as_str()))
            };
            http::Response::builder()
                .status(answer.status)
                .header("Content-Type", answer.kind)
                // The page only ever talks to itself; the engine fetches the feeds.
                .header("Content-Security-Policy", "default-src 'self' 'unsafe-inline'")
                .body(answer.body)
                .expect("static headers")
        })
        .setup(move |app| {
            let data = app.path().app_data_dir()?;
            let running = engine.get_or_init(|| Engine::start(Options { data, demo }));
            let handle = app.handle().clone();
            running.on_alert(move |title, body| {
                // Refused or unavailable notifications leave the in-app banner.
                let _ = handle.notification().builder().title(title).body(body).show();
            });
            let url = WebviewUrl::CustomProtocol("citygrid://localhost/".parse()?);
            WebviewWindowBuilder::new(app, "main", url)
                .title("City Grid")
                .inner_size(1280.0, 820.0)
                .min_inner_size(900.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("could not start City Grid");
}
