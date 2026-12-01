//! Pure RGB pixel inversion utilities for full-slide dark mode rendering.

/// Performs a pure RGB inversion (`255 - R`, `255 - G`, `255 - B`) in place
/// across an RGBA8 pixel buffer while preserving each pixel's alpha channel.
pub fn invert_rgb_in_place(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for pixel in pixels {
        pixel[0] = 255 - pixel[0];
        pixel[1] = 255 - pixel[1];
        pixel[2] = 255 - pixel[2];
    }
}

/// Returns a newly allocated RGBA8 buffer with all RGB channels inverted
/// (`255 - R`, `255 - G`, `255 - B`) and alpha channels preserved.
pub fn invert_rgb(rgba: &[u8]) -> Vec<u8> {
    let mut inverted = rgba.to_vec();
    invert_rgb_in_place(&mut inverted);
    inverted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverts_white_to_black_and_black_to_white() {
        let white = [255, 255, 255, 255];
        let black = [0, 0, 0, 255];

        assert_eq!(invert_rgb(&white), black);
        assert_eq!(invert_rgb(&black), white);
    }

    #[test]
    fn preserves_alpha_for_arbitrary_colors() {
        let input = [10, 128, 200, 180, 0, 255, 42, 0];
        let expected = [245, 127, 55, 180, 255, 0, 213, 0];

        assert_eq!(invert_rgb(&input), expected);
    }

    #[test]
    fn double_inversion_restores_original_pixels() {
        let original = vec![12, 34, 56, 255, 200, 150, 100, 128, 255, 0, 127, 64];
        let mut buffer = original.clone();

        invert_rgb_in_place(&mut buffer);
        invert_rgb_in_place(&mut buffer);

        assert_eq!(buffer, original);
    }

    #[test]
    fn handles_empty_and_incomplete_trailing_bytes_without_panicking() {
        let mut empty: Vec<u8> = Vec::new();
        invert_rgb_in_place(&mut empty);
        assert!(empty.is_empty());

        // 4 complete bytes + 2 trailing incomplete bytes
        let mut trailing = vec![10, 20, 30, 255, 99, 88];
        invert_rgb_in_place(&mut trailing);
        assert_eq!(trailing, vec![245, 235, 225, 255, 99, 88]);
    }
}
