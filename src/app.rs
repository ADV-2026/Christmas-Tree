use crate::egui_canvas::{EguiCanvas, area};
use tree_core::{Snow, Tree};
use eframe::egui;

/// Seeds stay well below 2^53 so the seed field (f64 inside egui) is exact.
const MAX_SEED: u64 = 1_000_000_000;

/// GUI state.
pub struct TreeApp {
    tree: Tree,
    snow: Snow,
    /// Snow clock (seconds); only advances while snow is shown.
    snow_time: f32,
    /// Grow progress, 0..1 (shown as 0..100 %).
    progress: f32,
    playing: bool,
    /// Seconds for a full 0 → 100 % growth.
    grow_seconds: f32,
    show_snow: bool,
    twinkle: bool,
    seed_counter: u64,
}

impl TreeApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let seed = initial_seed() % MAX_SEED;
        Self {
            tree: Tree::generate(seed),
            snow: Snow::new(0xABCD, 260),
            snow_time: 0.0,
            progress: 0.0,
            playing: true,
            grow_seconds: 8.0,
            show_snow: true,
            twinkle: true,
            seed_counter: seed,
        }
    }

    /// Build a brand-new random tree and restart the grow animation.
    fn regenerate(&mut self) {
        self.seed_counter = self
            .seed_counter
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.set_seed((self.seed_counter >> 33) % MAX_SEED);
    }

    fn set_seed(&mut self, seed: u64) {
        self.tree = Tree::generate(seed);
        self.progress = 0.0;
        self.playing = true;
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("🎄 Regenerate")
                .on_hover_text("Create a new random tree (R)")
                .clicked()
            {
                self.regenerate();
            }

            let play_label = if self.playing { "⏸ Pause" } else { "▶ Play" };
            if ui.button(play_label).clicked() {
                if !self.playing && self.progress >= 1.0 {
                    self.progress = 0.0;
                }
                self.playing = !self.playing;
            }
            if ui.button("⟲ Replay").clicked() {
                self.progress = 0.0;
                self.playing = true;
            }

            ui.separator();
            ui.label("Growth:");
            let mut percent = self.progress * 100.0;
            // Only display rounded: rounding the value itself would count as a
            // change every frame and pause the animation.
            let resp = ui.add(
                egui::Slider::new(&mut percent, 0.0..=100.0)
                    .custom_formatter(|v, _| format!("{v:.0}"))
                    .suffix(" %"),
            );
            if resp.changed() && (resp.dragged() || resp.has_focus() || resp.clicked()) {
                self.progress = percent / 100.0;
                self.playing = false;
            }

            ui.separator();
            ui.label("Duration:");
            ui.add(
                egui::Slider::new(&mut self.grow_seconds, 2.0..=30.0)
                    .suffix(" s")
                    .fixed_decimals(0),
            );

            ui.separator();
            ui.label("Seed:");
            let mut seed = self.tree.seed;
            if ui
                .add(egui::DragValue::new(&mut seed).range(0..=MAX_SEED - 1))
                .changed()
                && seed != self.tree.seed
            {
                self.set_seed(seed);
            }

            ui.separator();
            ui.checkbox(&mut self.show_snow, "Snow");
            ui.checkbox(&mut self.twinkle, "Twinkle");
        });
    }
}

impl eframe::App for TreeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (dt, time, r_pressed, space_pressed) = ctx.input(|i| {
            (
                i.stable_dt.min(0.1),
                i.time as f32,
                i.key_pressed(egui::Key::R),
                i.key_pressed(egui::Key::Space),
            )
        });
        if r_pressed {
            self.regenerate();
        }
        if space_pressed {
            self.playing = !self.playing;
        }

        if self.playing {
            self.progress += dt / self.grow_seconds;
            if self.progress >= 1.0 {
                self.progress = 1.0;
                self.playing = false;
            }
        }
        if self.show_snow {
            self.snow_time += dt;
        }

        egui::Panel::top("controls").show(ui, |ui| {
            ui.add_space(4.0);
            self.controls(ui);
            ui.add_space(4.0);
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter_at(rect);
                let mut canvas = EguiCanvas { painter: &painter };
                self.tree
                    .paint(&mut canvas, area(rect), self.progress, time, self.twinkle);
                if self.show_snow {
                    self.snow.paint(&mut canvas, area(rect), self.snow_time);
                }
                painter.text(
                    rect.right_bottom() + egui::vec2(-10.0, -8.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{:.0} %", self.progress * 100.0),
                    egui::FontId::proportional(16.0),
                    egui::Color32::from_rgb(60, 70, 85),
                );
            });

        // snow, lights and growth are animated: keep repainting
        ctx.request_repaint();
    }
}

fn initial_seed() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(2026)
    }
    #[cfg(target_arch = "wasm32")]
    {
        // std::time::SystemTime panics in the browser; use performance.now()
        (js_now_millis() * 1000.0) as u64
    }
}

#[cfg(target_arch = "wasm32")]
fn js_now_millis() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now() + p.time_origin())
        .unwrap_or(2026.0)
}
