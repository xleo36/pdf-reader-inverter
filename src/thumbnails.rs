//! Lazy, budgeted slide thumbnail cache for fast preview navigation in the sidebar.

use std::collections::{hash_map::Entry, HashMap};

use eframe::egui;

use crate::invert;
use crate::pdf::{PdfEngine, RenderedSlide};

pub const THUMB_RENDER_WIDTH_PX: i32 = 240;
pub const THUMB_RENDER_MAX_HEIGHT_PX: i32 = 240;
pub const MAX_THUMBS_PER_FRAME: usize = 2;

struct ThumbnailEntry {
    slide: RenderedSlide,
    texture: egui::TextureHandle,
    inverted: bool,
}

/// Caches rasterized slide thumbnails and their GPU textures, re-inverting on mode changes
/// without re-rasterizing via PDFium.
pub struct ThumbnailCache {
    entries: HashMap<usize, ThumbnailEntry>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbnailCache {
    /// Creates an empty thumbnail cache.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Clears all cached thumbnails (called when opening a new PDF document).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns a GPU texture handle for `page_index`, rendering at most `budget_remaining`
    /// new pages per frame so sidebar scrolling remains responsive on large decks.
    pub fn get_or_render(
        &mut self,
        ctx: &egui::Context,
        engine: &PdfEngine,
        page_index: usize,
        dark_mode: bool,
        budget_remaining: &mut usize,
    ) -> Option<&egui::TextureHandle> {
        match self.entries.entry(page_index) {
            Entry::Occupied(occupied) => {
                let entry = occupied.into_mut();
                if entry.inverted != dark_mode {
                    let image = build_color_image(&entry.slide, dark_mode);
                    entry.texture = ctx.load_texture(
                        format!("slide_thumb_{page_index}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    entry.inverted = dark_mode;
                }
                Some(&entry.texture)
            }
            Entry::Vacant(vacant) => {
                if *budget_remaining == 0 {
                    ctx.request_repaint();
                    return None;
                }

                *budget_remaining -= 1;
                let slide = engine
                    .render_page(
                        page_index,
                        THUMB_RENDER_WIDTH_PX,
                        THUMB_RENDER_MAX_HEIGHT_PX,
                    )
                    .ok()?;

                let image = build_color_image(&slide, dark_mode);
                let texture = ctx.load_texture(
                    format!("slide_thumb_{page_index}"),
                    image,
                    egui::TextureOptions::LINEAR,
                );

                let entry = vacant.insert(ThumbnailEntry {
                    slide,
                    texture,
                    inverted: dark_mode,
                });
                Some(&entry.texture)
            }
        }
    }
}

fn build_color_image(slide: &RenderedSlide, dark_mode: bool) -> egui::ColorImage {
    if dark_mode {
        let inverted = invert::invert_rgb(&slide.rgba_pixels);
        egui::ColorImage::from_rgba_unmultiplied([slide.width, slide.height], &inverted)
    } else {
        egui::ColorImage::from_rgba_unmultiplied([slide.width, slide.height], &slide.rgba_pixels)
    }
}
