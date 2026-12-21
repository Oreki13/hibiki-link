use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "dashboard";

pub fn open(app: &AppHandle) {
    open_page(app, "");
}

pub fn open_page(app: &AppHandle, page: &'static str) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = show(&app, page) {
            eprintln!("Gagal membuka dashboard Hibiki Link: {error}");
        }
    });
}

fn show(app: &AppHandle, page: &str) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        if window.is_minimized()? {
            window.unminimize()?;
        }
        if !page.is_empty() {
            window.eval(format!("location.hash = '{page}'"))?;
        }
        return window.set_focus();
    }

    let url = if !page.is_empty() {
        WebviewUrl::App(format!("index.html#{page}").into())
    } else {
        WebviewUrl::default()
    };
    WebviewWindowBuilder::new(app, LABEL, url)
        .title("Hibiki Link")
        .inner_size(1196.0, 720.0)
        .min_inner_size(760.0, 540.0)
        .prevent_overflow()
        .theme(Some(tauri::Theme::Dark))
        .background_color(tauri::window::Color(20, 19, 17, 255))
        .center()
        .build()?;
    Ok(())
}
