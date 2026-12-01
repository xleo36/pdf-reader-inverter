//! Native egui/eframe GUI application for reading lecture slides with full-slide dark mode inversion.

use std::path::PathBuf;

use eframe::egui;
use egui::scroll_area::ScrollBarVisibility;

use crate::invert;
use crate::mask::{DragMode, MaskPatch};
use crate::pdf::{PdfEngine, RenderedSlide};
use crate::thumbnails::{self, ThumbnailCache};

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
    show_sidebar: bool,
    scroll_sidebar_to_current: bool,
    thumbnails: ThumbnailCache,
    masks: Vec<MaskPatch>,
    masks_visible: bool,
    next_mask_id: u64,
    active_mask_drag: Option<(u64, DragMode)>,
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
            show_sidebar: true,
            scroll_sidebar_to_current: false,
            thumbnails: ThumbnailCache::new(),
            masks: Vec::new(),
            masks_visible: true,
            next_mask_id: 1,
            active_mask_drag: None,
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
                    self.thumbnails.clear();
                    self.scroll_sidebar_to_current = true;
                    self.active_mask_drag = None;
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
        self.go_to_page_with_scroll(page_index, true);
    }

    fn go_to_page_with_scroll(&mut self, page_index: usize, scroll_sidebar: bool) {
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
            if scroll_sidebar {
                self.scroll_sidebar_to_current = true;
            }
        }
        self.page_jump_input = (self.current_page + 1).to_string();
    }

    fn add_mask_patch(&mut self) {
        let id = self.next_mask_id;
        self.next_mask_id += 1;
        self.masks
            .push(MaskPatch::default_bottom_right(id, self.masks.len()));
        self.masks_visible = true;
    }

    fn toggle_masks(&mut self) {
        if self.masks.is_empty() {
            self.add_mask_patch();
        } else {
            self.masks_visible = !self.masks_visible;
        }
    }

    fn clear_masks(&mut self) {
        self.masks.clear();
        self.active_mask_drag = None;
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

        let (next, prev, first, last, toggle_dark, fit, toggle_sidebar, toggle_masks) =
            ctx.input(|i| {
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
                    i.key_pressed(egui::Key::S),
                    i.key_pressed(egui::Key::M),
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
        if toggle_sidebar {
            self.show_sidebar = !self.show_sidebar;
            if self.show_sidebar {
                self.scroll_sidebar_to_current = true;
            }
        }
        if toggle_masks && self.has_document() {
            self.toggle_masks();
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

                ui.add_enabled_ui(has_doc, |ui| {
                    if ui
                        .selectable_label(self.show_sidebar, "Slides")
                        .on_hover_text("Show/hide slide preview sidebar (S)")
                        .clicked()
                    {
                        self.show_sidebar = !self.show_sidebar;
                        if self.show_sidebar {
                            self.scroll_sidebar_to_current = true;
                        }
                    }
                });

                ui.separator();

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
                    .add_enabled(has_doc, egui::Button::new("+ Mask"))
                    .on_hover_text(
                        "Add a fixed resizable background patch to hide page numbers or logos (M)",
                    )
                    .clicked()
                {
                    self.add_mask_patch();
                }

                if !self.masks.is_empty() {
                    if ui
                        .selectable_label(
                            self.masks_visible,
                            format!("Masks ({})", self.masks.len()),
                        )
                        .on_hover_text("Show/hide mask patches (M)")
                        .clicked()
                    {
                        self.masks_visible = !self.masks_visible;
                    }

                    if ui
                        .button("Clear")
                        .on_hover_text("Remove all mask patches")
                        .clicked()
                    {
                        self.clear_masks();
                    }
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

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        let Ok(engine) = &self.engine else {
            return;
        };
        let page_count = engine.page_count();
        if page_count == 0 {
            return;
        }

        let aspect = engine
            .page_dimensions_pt(0)
            .map(|(w, h)| (w / h.max(1.0)).clamp(0.5, 2.2))
            .unwrap_or(16.0 / 9.0);

        let current_page = self.current_page;
        let dark_mode = self.dark_mode;
        let scroll_to_current = self.scroll_sidebar_to_current;
        self.scroll_sidebar_to_current = false;

        let mut clicked_page: Option<usize> = None;

        egui::SidePanel::left("slide_sidebar")
            .resizable(true)
            .default_width(210.0)
            .min_width(150.0)
            .max_width(340.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.strong("Slides");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{page_count} total")).weak());
                    });
                });
                ui.separator();

                let card_pad = 6.0;
                let label_h = 18.0;
                let thumb_w = (ui.available_width() - 24.0).max(80.0);
                let thumb_h = (thumb_w / aspect).clamp(60.0, 220.0);
                let row_height = thumb_h + label_h + card_pad * 2.0;

                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if scroll_to_current {
                    let row_step = row_height + ui.spacing().item_spacing.y;
                    let view_h = ui.available_height();
                    let target_y = (current_page as f32 * row_step) - (view_h - row_height) * 0.5;
                    scroll = scroll.vertical_scroll_offset(target_y.max(0.0));
                }

                let mut thumb_budget = thumbnails::MAX_THUMBS_PER_FRAME;

                scroll.show_rows(ui, row_height, page_count, |ui, row_range| {
                    for idx in row_range {
                        let card_size = egui::vec2(ui.available_width(), row_height);
                        let (card_rect, response) =
                            ui.allocate_exact_size(card_size, egui::Sense::click());

                        let is_selected = idx == current_page;
                        let card_bg = if is_selected {
                            egui::Color32::from_rgb(38, 62, 92)
                        } else if response.hovered() {
                            egui::Color32::from_gray(42)
                        } else {
                            egui::Color32::from_gray(28)
                        };

                        ui.painter()
                            .rect_filled(card_rect, egui::CornerRadius::same(4), card_bg);

                        if is_selected {
                            ui.painter().rect_stroke(
                                card_rect,
                                egui::CornerRadius::same(4),
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 175, 255)),
                                egui::StrokeKind::Inside,
                            );
                        }

                        let inner = card_rect.shrink(card_pad);
                        let img_area = egui::Rect::from_min_max(
                            inner.min,
                            egui::pos2(inner.max.x, (inner.max.y - label_h).max(inner.min.y + 1.0)),
                        );

                        if let Some(tex) = self.thumbnails.get_or_render(
                            ctx,
                            engine,
                            idx,
                            dark_mode,
                            &mut thumb_budget,
                        ) {
                            let tex_size = tex.size_vec2();
                            let tex_aspect = tex_size.x / tex_size.y.max(1.0);
                            let area_w = img_area.width().max(1.0);
                            let area_h = img_area.height().max(1.0);
                            let (fit_w, fit_h) = if area_w / area_h > tex_aspect {
                                (area_h * tex_aspect, area_h)
                            } else {
                                (area_w, area_w / tex_aspect)
                            };
                            let img_rect = egui::Rect::from_center_size(
                                img_area.center(),
                                egui::vec2(fit_w, fit_h),
                            );
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                egui::Color32::WHITE,
                            );
                            ui.painter().rect_stroke(
                                img_rect,
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.0_f32, egui::Color32::from_gray(70)),
                                egui::StrokeKind::Inside,
                            );
                        } else {
                            let placeholder_color = if dark_mode {
                                egui::Color32::from_gray(16)
                            } else {
                                egui::Color32::from_gray(225)
                            };
                            ui.painter().rect_filled(
                                img_area,
                                egui::CornerRadius::same(2),
                                placeholder_color,
                            );
                        }

                        let label_pos =
                            egui::pos2(card_rect.center().x, inner.max.y - label_h * 0.5 + 2.0);
                        let label_color = if is_selected {
                            egui::Color32::from_rgb(160, 210, 255)
                        } else {
                            egui::Color32::from_gray(205)
                        };
                        ui.painter().text(
                            label_pos,
                            egui::Align2::CENTER_CENTER,
                            format!("Slide {}", idx + 1),
                            egui::FontId::proportional(12.0),
                            label_color,
                        );

                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() {
                            clicked_page = Some(idx);
                        }
                    }
                });
            });

        if let Some(page) = clicked_page {
            self.go_to_page_with_scroll(page, false);
        }
    }

    fn render_masks(&mut self, ui: &mut egui::Ui, slide_rect: egui::Rect, is_fullscreen: bool) {
        if !self.masks_visible || self.masks.is_empty() {
            return;
        }

        let mask_fill = if self.dark_mode {
            egui::Color32::BLACK
        } else {
            egui::Color32::WHITE
        };

        if is_fullscreen {
            let painter = ui.painter();
            for patch in &self.masks {
                let draw_rect = patch.to_screen_rect(slide_rect).intersect(slide_rect);
                painter.rect_filled(draw_rect, egui::CornerRadius::ZERO, mask_fill);
            }
            return;
        }

        let mut remove_id: Option<u64> = None;

        for patch in &mut self.masks {
            let rect = patch.to_screen_rect(slide_rect);
            let id = ui.make_persistent_id(("mask_patch", patch.id));
            let response = ui.interact(rect, id, egui::Sense::click_and_drag());

            if response.drag_started() {
                let pointer_pos = ui
                    .input(|i| i.pointer.interact_pos())
                    .unwrap_or_else(|| rect.center());
                let mode = MaskPatch::hit_test_drag_mode(rect, pointer_pos);
                self.active_mask_drag = Some((patch.id, mode));
            }

            if response.dragged() {
                if let Some((active_id, mode)) = self.active_mask_drag {
                    if active_id == patch.id {
                        let delta = response.drag_delta();
                        let dx_norm = delta.x / slide_rect.width().max(1.0);
                        let dy_norm = delta.y / slide_rect.height().max(1.0);
                        patch.apply_drag(mode, dx_norm, dy_norm);
                    }
                }
            }

            if response.drag_stopped()
                && self
                    .active_mask_drag
                    .is_some_and(|(active_id, _)| active_id == patch.id)
            {
                self.active_mask_drag = None;
            }

            if response.secondary_clicked() {
                remove_id = Some(patch.id);
            }

            let dragging_this = self
                .active_mask_drag
                .filter(|(active_id, _)| *active_id == patch.id);

            if let Some((_, mode)) = dragging_this {
                ui.ctx()
                    .set_cursor_icon(MaskPatch::cursor_for_mode(mode, true));
            } else if response.hovered() {
                if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                    let mode = MaskPatch::hit_test_drag_mode(rect, pos);
                    ui.ctx()
                        .set_cursor_icon(MaskPatch::cursor_for_mode(mode, false));
                }
            }

            let draw_rect = patch.to_screen_rect(slide_rect).intersect(slide_rect);
            let is_active = dragging_this.is_some() || response.hovered();
            let border_color = if is_active {
                egui::Color32::from_rgb(90, 180, 255)
            } else if self.dark_mode {
                egui::Color32::from_rgba_unmultiplied(180, 180, 180, 175)
            } else {
                egui::Color32::from_rgba_unmultiplied(70, 70, 70, 175)
            };

            {
                let painter = ui.painter();
                painter.rect_filled(draw_rect, egui::CornerRadius::ZERO, mask_fill);
                painter.rect_stroke(
                    draw_rect,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(if is_active { 1.5_f32 } else { 1.0_f32 }, border_color),
                    egui::StrokeKind::Inside,
                );

                if draw_rect.width() >= 14.0 && draw_rect.height() >= 14.0 {
                    let br = draw_rect.right_bottom();
                    let grip_stroke = egui::Stroke::new(1.0_f32, border_color);
                    painter.line_segment(
                        [br - egui::vec2(8.0, 2.0), br - egui::vec2(2.0, 8.0)],
                        grip_stroke,
                    );
                    painter.line_segment(
                        [br - egui::vec2(5.0, 2.0), br - egui::vec2(2.0, 5.0)],
                        grip_stroke,
                    );
                }
            }

            if self.active_mask_drag.is_none() {
                response.on_hover_text(
                    "Mask patch: drag inside to move, drag edges/corners to resize, right-click to remove.\nBorders disappear automatically in Fullscreen (F11).",
                );
            }
        }

        if let Some(id) = remove_id {
            self.masks.retain(|patch| patch.id != id);
            if self
                .active_mask_drag
                .is_some_and(|(active_id, _)| active_id == id)
            {
                self.active_mask_drag = None;
            }
        }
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
                                 Shortcuts: Left/Right = Navigate | S = Slide previews | D/I = Dark Mode | M = Mask patch | F = Fit | F11 = Fullscreen (Esc to exit)",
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
            let tex_id = texture.id();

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
                    let mut slide_rect_out: Option<egui::Rect> = None;

                    if pad_y > 0.0 {
                        ui.add_space(pad_y);
                    }
                    ui.horizontal(|ui| {
                        if pad_x > 0.0 {
                            ui.add_space(pad_x);
                        }
                        let sized_tex = egui::load::SizedTexture::new(tex_id, display_size);
                        let img_resp = ui.add(egui::Image::from_texture(sized_tex));
                        slide_rect_out = Some(img_resp.rect);
                        if pad_x > 0.0 {
                            ui.add_space(pad_x);
                        }
                    });
                    if pad_y > 0.0 {
                        ui.add_space(pad_y);
                    }

                    if let Some(slide_rect) = slide_rect_out {
                        self.render_masks(ui, slide_rect, is_fullscreen);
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
            if self.show_sidebar && self.has_document() {
                self.render_sidebar(ctx);
            }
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
