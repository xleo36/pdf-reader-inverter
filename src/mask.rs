//! Fixed, resizable background-colored patches for masking recurring slide elements
//! such as PowerPoint page numbers or corner logos.

use eframe::egui;

const MIN_MASK_SIZE: f32 = 0.02;
const DEFAULT_MASK_WIDTH: f32 = 0.12;
const DEFAULT_MASK_HEIGHT: f32 = 0.08;
const HANDLE_MARGIN_PX: f32 = 8.0;

/// Active pointer interaction mode for a mask patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    Move,
    Resize {
        left: bool,
        right: bool,
        top: bool,
        bottom: bool,
    },
}

/// A rectangular mask stored in normalized slide coordinates (`0.0..=1.0`).
///
/// Storing coordinates relative to the slide ensures the patch stays locked over the exact
/// same region across different slides, zoom levels, window resizes, and fullscreen mode.
#[derive(Debug, Clone, Copy)]
pub struct MaskPatch {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MaskPatch {
    /// Creates a new mask patch near the bottom-right corner of the slide.
    pub fn default_bottom_right(id: u64, existing_count: usize) -> Self {
        let offset = (existing_count % 5) as f32 * 0.03;
        Self {
            id,
            x: (0.86 - offset).max(0.05),
            y: (0.90 - offset).max(0.05),
            w: DEFAULT_MASK_WIDTH,
            h: DEFAULT_MASK_HEIGHT,
        }
    }

    /// Maps the normalized patch coordinates into screen-space coordinates within `slide_rect`.
    pub fn to_screen_rect(self, slide_rect: egui::Rect) -> egui::Rect {
        let min = egui::pos2(
            slide_rect.left() + self.x * slide_rect.width(),
            slide_rect.top() + self.y * slide_rect.height(),
        );
        let size = egui::vec2(self.w * slide_rect.width(), self.h * slide_rect.height());
        egui::Rect::from_min_size(min, size)
    }

    /// Determines whether `pos` hits an edge/corner resize zone or the interior move zone.
    pub fn hit_test_drag_mode(rect: egui::Rect, pos: egui::Pos2) -> DragMode {
        let edge = HANDLE_MARGIN_PX
            .min(rect.width() * 0.3)
            .min(rect.height() * 0.3);

        let left = (pos.x - rect.left()).abs() <= edge;
        let right = (rect.right() - pos.x).abs() <= edge;
        let top = (pos.y - rect.top()).abs() <= edge;
        let bottom = (rect.bottom() - pos.y).abs() <= edge;

        if left || right || top || bottom {
            DragMode::Resize {
                left,
                right,
                top,
                bottom,
            }
        } else {
            DragMode::Move
        }
    }

    /// Applies a normalized pointer delta (`dx_norm`, `dy_norm`) according to `mode`,
    /// clamping all edges within the slide bounds `[0.0, 1.0]` and enforcing `MIN_MASK_SIZE`.
    pub fn apply_drag(&mut self, mode: DragMode, dx_norm: f32, dy_norm: f32) {
        match mode {
            DragMode::Move => {
                self.x = (self.x + dx_norm).clamp(0.0, (1.0 - self.w).max(0.0));
                self.y = (self.y + dy_norm).clamp(0.0, (1.0 - self.h).max(0.0));
            }
            DragMode::Resize {
                left,
                right,
                top,
                bottom,
            } => {
                let mut l = self.x;
                let mut r = self.x + self.w;
                let mut t = self.y;
                let mut b = self.y + self.h;

                if left {
                    l = (l + dx_norm).clamp(0.0, r - MIN_MASK_SIZE);
                } else if right {
                    r = (r + dx_norm).clamp(l + MIN_MASK_SIZE, 1.0);
                }

                if top {
                    t = (t + dy_norm).clamp(0.0, b - MIN_MASK_SIZE);
                } else if bottom {
                    b = (b + dy_norm).clamp(t + MIN_MASK_SIZE, 1.0);
                }

                self.x = l;
                self.y = t;
                self.w = r - l;
                self.h = b - t;
            }
        }
    }

    /// Returns the appropriate mouse cursor icon for the given `DragMode`.
    pub fn cursor_for_mode(mode: DragMode, dragging: bool) -> egui::CursorIcon {
        match mode {
            DragMode::Move => {
                if dragging {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                }
            }
            DragMode::Resize {
                left,
                right,
                top,
                bottom,
            } => {
                if (left && top) || (right && bottom) {
                    egui::CursorIcon::ResizeNwSe
                } else if (right && top) || (left && bottom) {
                    egui::CursorIcon::ResizeNeSw
                } else if left || right {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_normalized_coords_to_screen_rect() {
        let patch = MaskPatch {
            id: 1,
            x: 0.5,
            y: 0.25,
            w: 0.2,
            h: 0.1,
        };
        let slide = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(1000.0, 500.0));
        let screen = patch.to_screen_rect(slide);

        assert!((screen.left() - 600.0).abs() < 0.01);
        assert!((screen.top() - 175.0).abs() < 0.01);
        assert!((screen.width() - 200.0).abs() < 0.01);
        assert!((screen.height() - 50.0).abs() < 0.01);
    }

    #[test]
    fn move_clamps_within_slide_bounds() {
        let mut patch = MaskPatch {
            id: 1,
            x: 0.8,
            y: 0.85,
            w: 0.15,
            h: 0.10,
        };

        patch.apply_drag(DragMode::Move, 0.5, 0.5);
        assert!((patch.x - 0.85).abs() < 1e-5);
        assert!((patch.y - 0.90).abs() < 1e-5);

        patch.apply_drag(DragMode::Move, -2.0, -2.0);
        assert!((patch.x - 0.0).abs() < 1e-5);
        assert!((patch.y - 0.0).abs() < 1e-5);
    }

    #[test]
    fn resize_enforces_min_size_and_slide_bounds() {
        let mut patch = MaskPatch {
            id: 1,
            x: 0.5,
            y: 0.5,
            w: 0.2,
            h: 0.2,
        };

        // Shrinking from bottom-right below MIN_MASK_SIZE stops at MIN_MASK_SIZE.
        patch.apply_drag(
            DragMode::Resize {
                left: false,
                right: true,
                top: false,
                bottom: true,
            },
            -0.5,
            -0.5,
        );
        assert!((patch.w - MIN_MASK_SIZE).abs() < 1e-5);
        assert!((patch.h - MIN_MASK_SIZE).abs() < 1e-5);

        // Expanding past slide edges clamps to 1.0.
        patch.apply_drag(
            DragMode::Resize {
                left: false,
                right: true,
                top: false,
                bottom: true,
            },
            1.0,
            1.0,
        );
        assert!((patch.x + patch.w - 1.0).abs() < 1e-5);
        assert!((patch.y + patch.h - 1.0).abs() < 1e-5);
    }

    #[test]
    fn hit_test_detects_edges_corners_and_interior() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 60.0));

        assert_eq!(
            MaskPatch::hit_test_drag_mode(rect, egui::pos2(50.0, 30.0)),
            DragMode::Move
        );
        assert_eq!(
            MaskPatch::hit_test_drag_mode(rect, egui::pos2(98.0, 58.0)),
            DragMode::Resize {
                left: false,
                right: true,
                top: false,
                bottom: true,
            }
        );
        assert_eq!(
            MaskPatch::hit_test_drag_mode(rect, egui::pos2(2.0, 30.0)),
            DragMode::Resize {
                left: true,
                right: false,
                top: false,
                bottom: false,
            }
        );
    }
}
