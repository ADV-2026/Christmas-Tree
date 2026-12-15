//! Fractal Christmas Tree — egui app for desktop and web (WASM via Trunk).

mod app;
mod egui_canvas;

// ---------------------------------------------------------------- desktop
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Fractal Christmas Tree")
            .with_inner_size([900.0, 1000.0])
            .with_min_inner_size([400.0, 450.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Fractal Christmas Tree",
        options,
        Box::new(|cc| Ok(Box::new(app::TreeApp::new(cc)))),
    )
}

// ---------------------------------------------------------------- web
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    eframe::WebLogger::init(log::LevelFilter::Debug).ok();
    let web_options = eframe::WebOptions::default();

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("no window")
            .document()
            .expect("no document");
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("canvas #the_canvas_id not found")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("#the_canvas_id is not a canvas");

        let result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|cc| Ok(Box::new(app::TreeApp::new(cc)))),
            )
            .await;

        if let Some(loading) = document.get_element_by_id("loading_text") {
            match result {
                Ok(_) => loading.remove(),
                Err(e) => {
                    loading.set_inner_html("<p>The app has crashed. See the developer console.</p>");
                    panic!("Failed to start eframe: {e:?}");
                }
            }
        }
    });
}
