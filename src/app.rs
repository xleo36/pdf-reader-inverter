//! Native egui/eframe GUI application for reading lecture slides with full-slide dark mode inversion.

use std::path::PathBuf;

use eframe::egui;
use egui::scroll_area::ScrollBarVisibility;

use crate::invert;
use crate::pdf::{PdfEngine, RenderedSlide};

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const ZOOM_STEP: f32 = 0.25;
const CANVAS_MARGIN: f32 = 20.0;
const RENDER_BUCKET_PX: i32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderKey {
    page_index: usize,
    target_width_px: i32,
    max_height_px: i32,
}

/// Main application state for the PDF lecture slide reader.
pub struct SlideReaderApp {
    engine: Result<PdfEngine, String>,
    current_page: usize,
    page_jump_input: String,
    dark_mode: bool,
    zoom: f32,
    cached_slide: Option<RenderedSlide>,
    cached_render_key: Option<RenderKey>,
    texture: Option<egui::TextureHandle>,
    texture_inverted: bool,
    error_message: Option<String>,
}

impl SlideReaderApp {
    /// Creates the application state, configures dark UI visuals, and optionally opens an initial PDF.
    pub fn new(cc: &eframe::CreationContext<'_>, initial_pdf: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let engine = PdfEngine::new();
        let mut app = Self {
            engine,
            current_page: 0,
            page_jump_input: String::from("1"),
            dark_mode: true,
            zoom: 1.0,
            cached_slide: None,
            cached_render_key: None,
            texture: None,
            texture_inverted: true,
            error_message: None,
        };

        if let Some(path) = initial_pdf {
            app.load_pdf(path);
        }

        app
    }

    fn is_fullscreen(ctx: &egui::Context) -> bool {
        ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    }

    fn set_fullscreen(ctx: &egui::Context, fullscreen: bool) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }

    fn page_count(&self) -> usize {
        self.engine.as_ref().map_or(0, PdfEngine::page_count)
    }

    fn has_document(&self) -> bool {
        self.engine.as_ref().is_ok_and(PdfEngine::has_document)
    }

    fn open_file_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Open Lecture Slides (PDF)")
            .add_filter("PDF Documents", &["pdf"])
            .pick_file();

        if let Some(path) = picked {
            self.load_pdf(path);
        }
    }

    fn load_pdf(&mut self, path: PathBuf) {
        match self.engine.as_mut() {
            Ok(engine) => match engine.open(path) {
                Ok(_page_count) => {
                    self.current_page = 0;
                    self.page_jump_input = String::from("1");
                    self.zoom = 1.0;
                    self.cached_slide = None;
                    self.cached_render_key = None;
                    self.texture = None;
                    self.error_message = None;
                }
                Err(err) => {
                    self.error_message = Some(err);
                }
            },
            Err(init_err) => {
                self.error_message = Some(init_err.clone());
            }
        }
    }

    fn go_to_page(&mut self, page_index: usize) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let clamped = page_index.min(count - 1);
        if clamped != self.current_page {
            self.current_page = clamped;
            self.cached_slide = None;
            self.cached_render_key = None;
            self.texture = None;
        }
        self.page_jump_input = (self.current_page + 1).to_string();
    }

    fn prev_page(&mut self) {
        if self.current_page > 0 {
            self.go_to_page(self.current_page - 1);
        }
    }

    fn next_page(&mut self) {
        let count = self.page_count();
        if self.current_page + 1 < count {
            self.go_to_page(self.current_page + 1);
        }
    }

    fn first_page(&mut self) {
        self.go_to_page(0);
    }

    fn last_page(&mut self) {
        let count = self.page_count();
        if count > 0 {
            self.go_to_page(count - 1);
        }
    }

    fn adjust_zoom(&mut self, delta: f32) {
        self.set_zoom(self.zoom + delta);
    }

    fn set_zoom(&mut self, new_zoom: f32) {
        self.zoom = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    fn zoom_in(&mut self) {
        self.adjust_zoom(ZOOM_STEP);
    }

    fn zoom_out(&mut self) {
        self.adjust_zoom(-ZOOM_STEP);
    }

    fn reset_zoom(&mut self) {
        self.zoom = 1.0;
    }

    fn toggle_dark_mode(&mut self, ctx: &egui::Context) {
        self.dark_mode = !self.dark_mode;
        if self.cached_slide.is_some() {
            self.upload_texture(ctx);
        }
    }

    fn upload_texture(&mut self, ctx: &egui::Context) {
        let Some(slide) = &self.cached_slide else {
            return;
        };

        let color_image = if self.dark_mode {
            let inverted = invert::invert_rgb(&slide.rgba_pixels);
            egui::ColorImage::from_rgba_unmultiplied([slide.width, slide.height], &inverted)
        } else {
            egui::ColorImage::from_rgba_unmultiplied(
                [slide.width, slide.height],
                &slide.rgba_pixels,
            )
        };

        self.texture =
            Some(ctx.load_texture("slide_page", color_image, egui::TextureOptions::LINEAR));
        self.texture_inverted = self.dark_mode;
    }

    fn ensure_slide_ready(
        &mut self,
        ctx: &egui::Context,
        viewport_size: egui::Vec2,
        margin: f32,
    ) -> Option<egui::Vec2> {
        let page_pt = match self.engine.as_ref() {
            Ok(engine) if engine.has_document() => {
                match engine.page_dimensions_pt(self.current_page) {
                    Ok(dims) => dims,
                    Err(err) => {
                        self.error_message = Some(err);
                        return None;
                    }
                }
            }
            _ => return None,
        };

        let display_size = fit_slide_size(page_pt, viewport_size, self.zoom, margin);
        let ppp = ctx.pixels_per_point().max(1.0);
        let render_key = RenderKey {
            page_index: self.current_page,
            target_width_px: quantize_up(display_size.x * ppp),
            max_height_px: quantize_up(display_size.y * ppp),
        };

        let needs_render =
            self.cached_render_key != Some(render_key) || self.cached_slide.is_none();

        if needs_render {
            let rendered = match self.engine.as_ref() {
                Ok(engine) => engine.render_page(
                    render_key.page_index,
                    render_key.target_width_px,
                    render_key.max_height_px,
                ),
                Err(err) => Err(err.clone()),
            };

            match rendered {
                Ok(slide) => {
                    self.cached_slide = Some(slide);
                    self.cached_render_key = Some(render_key);
                    self.upload_texture(ctx);
                }
                Err(err) => {
                    self.error_message = Some(err);
                    return None;
                }
            }
        } else if self.texture.is_none() || self.texture_inverted != self.dark_mode {
            self.upload_texture(ctx);
        }

        Some(display_size)
    }

    fn handle_inputs(&mut self, ctx: &egui::Context) {
        // Drag-and-drop local PDF files into the window.
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped_files {
            if let Some(path) = file.path {
                let is_pdf = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
                if is_pdf {
                    self.load_pdf(path);
                    break;
                }
            }
        }

        // Global shortcuts (work even if a widget has focus).
        let is_fs = Self::is_fullscreen(ctx);
        let (cmd_open, cmd_reset, cmd_zoom_in, cmd_zoom_out, zoom_delta, toggle_fs, exit_fs) = ctx
            .input(|i| {
                let cmd = i.modifiers.command;
                (
                    cmd && i.key_pressed(egui::Key::O),
                    cmd && i.key_pressed(egui::Key::Num0),
                    cmd && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus)),
                    cmd && i.key_pressed(egui::Key::Minus),
                    i.zoom_delta(),
                    i.key_pressed(egui::Key::F11)
                        || (i.modifiers.alt && i.key_pressed(egui::Key::Enter)),
                    is_fs && i.key_pressed(egui::Key::Escape),
                )
            });

        if toggle_fs {
            Self::set_fullscreen(ctx, !is_fs);
        } else if exit_fs {
            Self::set_fullscreen(ctx, false);
        }

        if cmd_open {
            self.open_file_dialog();
        }
        if cmd_reset {
            self.reset_zoom();
        }
        if cmd_zoom_in {
            self.zoom_in();
        }
        if cmd_zoom_out {
            self.zoom_out();
        }
        if (zoom_delta - 1.0).abs() > f32::EPSILON && self.has_document() {
            self.set_zoom(self.zoom * zoom_delta);
        }

        // Navigation and view shortcuts (ignored while typing in the slide jump box).
        if ctx.wants_keyboard_input() {
            return;
        }

        let (next, prev, first, last, toggle_dark, fit) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowRight)
                    || i.key_pressed(egui::Key::ArrowDown)
                    || i.key_pressed(egui::Key::PageDown)
                    || i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::ArrowLeft)
                    || i.key_pressed(egui::Key::ArrowUp)
                    || i.key_pressed(egui::Key::PageUp),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
                i.key_pressed(egui::Key::D) || i.key_pressed(egui::Key::I),
                i.key_pressed(egui::Key::F),
            )
        });

        if next {
            self.next_page();
        } else if prev {
            self.prev_page();
        } else if first {
            self.first_page();
        } else if last {
            self.last_page();
        }

        if toggle_dark {
            self.toggle_dark_mode(ctx);
        }
        if fit {
            self.reset_zoom();
        }
    }

    fn render_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Open PDF...")
                    .on_hover_text("Open a local PDF file (Ctrl/Cmd + O)")
                    .clicked()
                {
                    self.open_file_dialog();
                }

                ui.separator();

                let mode_label = if self.dark_mode {
                    "Dark Mode (Inverted)"
                } else {
                    "Normal Mode"
                };
                if ui
                    .selectable_label(self.dark_mode, mode_label)
                    .on_hover_text("Toggle full-slide RGB color inversion (D or I)")
                    .clicked()
                {
                    self.toggle_dark_mode(ctx);
                }

                ui.separator();

                let page_count = self.page_count();
                let has_doc = page_count > 0;

                if ui
                    .add_enabled(has_doc && self.current_page > 0, egui::Button::new("Prev"))
                    .on_hover_text("Previous slide (Left / Up / PageUp)")
                    .clicked()
                {
                    self.prev_page();
                }

                let jump_response = ui.add_enabled(
                    has_doc,
                    egui::TextEdit::singleline(&mut self.page_jump_input)
                        .desired_width(38.0)
                        .horizontal_align(egui::Align::Center),
                );
                if jump_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Ok(page_num) = self.page_jump_input.trim().parse::<usize>() {
                        if page_num >= 1 {
                            self.go_to_page(page_num - 1);
                        }
                    }
                    self.page_jump_input = (self.current_page + 1).to_string();
                }

                ui.label(format!("/ {page_count}"));

                if ui
                    .add_enabled(
                        has_doc && self.current_page + 1 < page_count,
                        egui::Button::new("Next"),
                    )
                    .on_hover_text("Next slide (Right / Down / PageDown / Space)")
                    .clicked()
                {
                    self.next_page();
                }

                ui.separator();

                if ui
                    .add_enabled(has_doc && self.zoom > MIN_ZOOM, egui::Button::new("-"))
                    .on_hover_text("Zoom out (Ctrl/Cmd + -)")
                    .clicked()
                {
                    self.zoom_out();
                }

                let zoom_pct = (self.zoom * 100.0).round() as i32;
                if ui
                    .add_enabled(has_doc, egui::Button::new(format!("{zoom_pct}%")))
                    .on_hover_text("Reset to Fit Window (F or Ctrl/Cmd + 0)")
                    .clicked()
                {
                    self.reset_zoom();
                }

                if ui
                    .add_enabled(has_doc && self.zoom < MAX_ZOOM, egui::Button::new("+"))
                    .on_hover_text("Zoom in (Ctrl/Cmd + +)")
                    .clicked()
                {
                    self.zoom_in();
                }

                if ui
                    .add_enabled(
                        has_doc && (self.zoom - 1.0).abs() > 0.001,
                        egui::Button::new("Fit"),
                    )
                    .on_hover_text("Fit slide to window (F)")
                    .clicked()
                {
                    self.reset_zoom();
                }

                ui.separator();

                if ui
                    .button("Fullscreen")
                    .on_hover_text(
                        "Enter fullscreen — hides toolbar, scrollbars & window bar (F11 / Alt+Enter, Esc to exit)",
                    )
                    .clicked()
                {
                    Self::set_fullscreen(ctx, true);
                }

                if let Ok(engine) = &self.engine {
                    if let Some(name) = engine.file_name() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(name).weak());
                        });
                    }
                }
            });
            ui.add_space(4.0);
        });
    }

    fn render_canvas(&mut self, ctx: &egui::Context, is_fullscreen: bool) {
        let canvas_bg = if self.dark_mode {
            egui::Color32::BLACK
        } else {
            egui::Color32::from_rgb(36, 36, 40)
        };

        let margin = if is_fullscreen { 0.0 } else { CANVAS_MARGIN };

        let frame = if is_fullscreen {
            egui::Frame::new()
                .fill(canvas_bg)
                .inner_margin(egui::Margin::ZERO)
        } else {
            egui::Frame::central_panel(&ctx.style()).fill(canvas_bg)
        };

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if let Some(err) = self.error_message.clone() {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(90, 24, 24))
                    .inner_margin(egui::Margin::same(10))
                    .corner_radius(egui::CornerRadius::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(egui::Color32::from_rgb(255, 210, 210), err);
                            if ui.button("Dismiss").clicked() {
                                self.error_message = None;
                            }
                        });
                    });
                ui.add_space(8.0);
            }

            if let Err(init_err) = &self.engine {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading("PDFium Library Not Found");
                        ui.add_space(8.0);
                        ui.label(init_err);
                    });
                });
                return;
            }

            if !self.has_document() {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading("PDF Reader Inverter");
                        ui.add_space(6.0);
                        ui.label(
                            "Lightweight dark-mode PDF viewer for lecture slides (pure RGB inversion).",
                        );
                        ui.add_space(14.0);
                        if ui.button("Open Lecture Slides (PDF)...").clicked() {
                            self.open_file_dialog();
                        }
                        ui.add_space(14.0);
                        ui.label(
                            egui::RichText::new(
                                "Tip: You can also drag and drop a .pdf file here.\n\
                                 Shortcuts: Left/Right arrows = Navigate slides | D/I = Toggle Dark Mode | F = Fit | F11 = Fullscreen (Esc to exit) | Ctrl+Scroll = Zoom",
                            )
                            .weak(),
                        );
                    });
                });
                return;
            }

            let viewport_size = ui.available_size();
            let Some(display_size) = self.ensure_slide_ready(ctx, viewport_size, margin) else {
                return;
            };

            let Some(texture) = &self.texture else {
                return;
            };

            let scroll_bar_visibility = if is_fullscreen {
                ScrollBarVisibility::AlwaysHidden
            } else {
                ScrollBarVisibility::VisibleWhenNeeded
            };

            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .scroll_bar_visibility(scroll_bar_visibility)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let avail = ui.available_size();
                    let pad_x = ((avail.x - display_size.x) * 0.5).max(margin);
                    let pad_y = ((avail.y - display_size.y) * 0.5).max(margin);

                    if pad_y > 0.0 {
                        ui.add_space(pad_y);
                    }
                    ui.horizontal(|ui| {
                        if pad_x > 0.0 {
                            ui.add_space(pad_x);
                        }
                        let sized_tex = egui::load::SizedTexture::new(texture.id(), display_size);
                        ui.add(egui::Image::from_texture(sized_tex));
                        if pad_x > 0.0 {
                            ui.add_space(pad_x);
                        }
                    });
                    if pad_y > 0.0 {
                        ui.add_space(pad_y);
                    }
                });
        });
    }
}

impl eframe::App for SlideReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_inputs(ctx);
        let is_fullscreen = Self::is_fullscreen(ctx);
        if !is_fullscreen {
            self.render_toolbar(ctx);
        }
        self.render_canvas(ctx, is_fullscreen);
    }
}

fn fit_slide_size(
    page_pt: (f32, f32),
    available: egui::Vec2,
    zoom: f32,
    margin: f32,
) -> egui::Vec2 {
    let w_pt = page_pt.0.max(1.0);
    let h_pt = page_pt.1.max(1.0);
    let avail_w = (available.x - margin * 2.0).max(64.0);
    let avail_h = (available.y - margin * 2.0).max(64.0);
    let fit_scale = (avail_w / w_pt).min(avail_h / h_pt);
    egui::vec2(w_pt * fit_scale * zoom, h_pt * fit_scale * zoom)
}

fn quantize_up(px: f32) -> i32 {
    let rounded = (px.ceil() as i32).max(64);
    let remainder = rounded % RENDER_BUCKET_PX;
    let bucketed = if remainder == 0 {
        rounded
    } else {
        rounded + (RENDER_BUCKET_PX - remainder)
    };
    bucketed.clamp(64, 4096)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_fit_fills_viewport_edge_to_edge() {
        let slide_pt = (1600.0, 900.0);
        let viewport = egui::vec2(1920.0, 1080.0);

        let fs_size = fit_slide_size(slide_pt, viewport, 1.0, 0.0);
        assert!((fs_size.x - 1920.0).abs() < 0.01);
        assert!((fs_size.y - 1080.0).abs() < 0.01);
    }

    #[test]
    fn windowed_fit_preserves_canvas_margin() {
        let slide_pt = (1600.0, 900.0);
        let viewport = egui::vec2(1640.0, 940.0);

        let win_size = fit_slide_size(slide_pt, viewport, 1.0, CANVAS_MARGIN);
        assert!((win_size.x - 1600.0).abs() < 0.01);
        assert!((win_size.y - 900.0).abs() < 0.01);
    }
}
