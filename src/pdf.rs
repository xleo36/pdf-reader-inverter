//! PDFium engine wrapper for loading PDFs and rasterizing lecture slides to RGBA bitmaps.

use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

const MIN_RENDER_DIMENSION: i32 = 64;
const MAX_RENDER_DIMENSION: i32 = 4096;

/// A rasterized PDF slide page in uninverted RGBA8 pixel format.
#[derive(Debug, Clone)]
pub struct RenderedSlide {
    pub width: usize,
    pub height: usize,
    pub rgba_pixels: Vec<u8>,
}

/// Manages the PDFium dynamic library bindings and the currently open PDF document.
pub struct PdfEngine {
    pdfium: &'static Pdfium,
    document: Option<PdfDocument<'static>>,
    file_path: Option<PathBuf>,
}

impl PdfEngine {
    /// Initializes PDFium by searching next to the executable, in `./libs`, in `./`,
    /// and finally in the OS system library paths.
    pub fn new() -> Result<Self, String> {
        let bindings = bind_pdfium_library()?;

        // Leak the single Pdfium instance once for the lifetime of the process so
        // `PdfDocument<'static>` can be stored cleanly and dropped when another file opens.
        let pdfium: &'static Pdfium = Box::leak(Box::new(Pdfium::new(bindings)));

        Ok(Self {
            pdfium,
            document: None,
            file_path: None,
        })
    }

    /// Opens a local PDF file and returns its total page count.
    pub fn open(&mut self, path: PathBuf) -> Result<usize, String> {
        let document = self
            .pdfium
            .load_pdf_from_file(&path, None)
            .map_err(|err| format!("Failed to open '{}': {err}", path.display()))?;

        let page_count = document.pages().len() as usize;
        if page_count == 0 {
            return Err(format!("The PDF '{}' contains 0 pages.", path.display()));
        }

        self.document = Some(document);
        self.file_path = Some(path);
        Ok(page_count)
    }

    /// Returns the number of pages in the currently open document, or `0` if none is open.
    pub fn page_count(&self) -> usize {
        self.document
            .as_ref()
            .map(|doc| doc.pages().len() as usize)
            .unwrap_or(0)
    }

    /// Returns the file name of the currently open PDF, if any.
    pub fn file_name(&self) -> Option<String> {
        self.file_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
    }

    /// Returns `true` if a PDF document is currently loaded.
    pub fn has_document(&self) -> bool {
        self.document.is_some()
    }

    /// Returns the `(width, height)` dimensions of `page_index` in PDF points (1/72 inch).
    pub fn page_dimensions_pt(&self, page_index: usize) -> Result<(f32, f32), String> {
        let doc = self
            .document
            .as_ref()
            .ok_or_else(|| "No PDF document is currently open.".to_string())?;

        let index = PdfPageIndex::try_from(page_index)
            .map_err(|_| format!("Page index {page_index} is out of range."))?;

        let page = doc
            .pages()
            .get(index)
            .map_err(|err| format!("Failed to load page {}: {err}", page_index + 1))?;

        Ok((page.width().value, page.height().value))
    }

    /// Rasterizes `page_index` into an RGBA8 bitmap scaled to fit within `target_width_px`
    /// and `max_height_px` while preserving aspect ratio.
    pub fn render_page(
        &self,
        page_index: usize,
        target_width_px: i32,
        max_height_px: i32,
    ) -> Result<RenderedSlide, String> {
        let doc = self
            .document
            .as_ref()
            .ok_or_else(|| "No PDF document is currently open.".to_string())?;

        let index = PdfPageIndex::try_from(page_index)
            .map_err(|_| format!("Page index {page_index} is out of range."))?;

        let page = doc
            .pages()
            .get(index)
            .map_err(|err| format!("Failed to access page {}: {err}", page_index + 1))?;

        let width_px = target_width_px.clamp(MIN_RENDER_DIMENSION, MAX_RENDER_DIMENSION);
        let max_height_px = max_height_px.clamp(MIN_RENDER_DIMENSION, MAX_RENDER_DIMENSION);

        // Explicitly clear to solid white so transparent PDF slide backgrounds invert to pure black.
        let render_config = PdfRenderConfig::new()
            .set_target_width(width_px)
            .set_maximum_height(max_height_px)
            .clear_before_rendering(true)
            .set_clear_color(PdfColor::WHITE);

        let bitmap = page
            .render_with_config(&render_config)
            .map_err(|err| format!("Failed to render page {}: {err}", page_index + 1))?;

        let width = bitmap.width() as usize;
        let height = bitmap.height() as usize;
        let rgba_pixels = bitmap.as_rgba_bytes();

        Ok(RenderedSlide {
            width,
            height,
            rgba_pixels,
        })
    }
}

fn bind_pdfium_library() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            candidate_dirs.push(exe_dir.to_path_buf());
        }
    }

    candidate_dirs.push(PathBuf::from("./libs"));
    candidate_dirs.push(PathBuf::from("./"));

    for dir in &candidate_dirs {
        let lib_path = Pdfium::pdfium_platform_library_name_at_path(dir);
        if let Ok(bindings) = Pdfium::bind_to_library(lib_path) {
            return Ok(bindings);
        }
    }

    Pdfium::bind_to_system_library().map_err(|err| {
        let lib_name = platform_library_filename();
        let searched = candidate_dirs
            .iter()
            .map(|dir| format!("  - {}", Path::new(dir).join(lib_name).display()))
            .collect::<Vec<_>>()
            .join("\n");

        format!(
            "Could not load the PDFium native library ({lib_name}).\n\
             \n\
             Searched locations:\n\
             {searched}\n\
             - System library paths\n\
             \n\
             Download prebuilt binaries for your OS from:\n\
             https://github.com/bblanchon/pdfium-binaries/releases\n\
             and place '{lib_name}' in the project root, './libs/', or next to the executable.\n\
             \n\
             Underlying error: {err}"
        )
    })
}

fn platform_library_filename() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "pdfium.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libpdfium.dylib"
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        "libpdfium.so"
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;

    use super::*;
    use crate::invert;

    /// Builds a valid 1-page PDF 1.4 document (400 x 300 pt) containing a black filled
    /// rectangle on the left half (`x: 0..200, y: 0..300`) and uncolored page on the right.
    fn build_minimal_test_pdf() -> Vec<u8> {
        let content_stream = b"0 0 0 rg\n0 0 200 300 re\nf\n";
        let obj4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content_stream.len(),
            std::str::from_utf8(content_stream).expect("valid ASCII stream")
        );

        let objects = [
            "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
            "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 300] /Contents 4 0 R >>\nendobj\n".to_string(),
            obj4,
        ];

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");

        let mut offsets = Vec::with_capacity(objects.len());
        for obj in &objects {
            offsets.push(pdf.len());
            pdf.extend_from_slice(obj.as_bytes());
        }

        let xref_offset = pdf.len();
        let _ = writeln!(pdf, "xref");
        let _ = writeln!(pdf, "0 {}", objects.len() + 1);
        let _ = writeln!(pdf, "0000000000 65535 f ");
        for offset in offsets {
            let _ = writeln!(pdf, "{offset:010} 00000 n ");
        }

        let _ = writeln!(pdf, "trailer");
        let _ = writeln!(pdf, "<< /Size {} /Root 1 0 R >>", objects.len() + 1);
        let _ = writeln!(pdf, "startxref");
        let _ = writeln!(pdf, "{xref_offset}");
        let _ = writeln!(pdf, "%%EOF");

        pdf
    }

    fn pixel_at(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let idx = (y * width + x) * 4;
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    }

    #[test]
    fn renders_pdf_page_with_pdfium_and_inverts_slide_pixels() {
        let temp_path = std::env::temp_dir().join("pdf_reader_inverter_test_slide.pdf");
        fs::write(&temp_path, build_minimal_test_pdf()).expect("write temporary test PDF");

        let mut engine = PdfEngine::new().expect("PdfEngine should locate and bind pdfium.dll");
        let page_count = engine
            .open(temp_path.clone())
            .expect("PdfEngine should open generated test PDF");
        assert_eq!(page_count, 1);
        assert_eq!(engine.page_count(), 1);
        assert!(engine.has_document());
        assert_eq!(
            engine.file_name().as_deref(),
            Some("pdf_reader_inverter_test_slide.pdf")
        );

        let (w_pt, h_pt) = engine
            .page_dimensions_pt(0)
            .expect("should read page dimensions");
        assert!((w_pt - 400.0).abs() < 0.01);
        assert!((h_pt - 300.0).abs() < 0.01);

        let slide = engine
            .render_page(0, 400, 300)
            .expect("should render page to RGBA bitmap");
        assert_eq!(slide.width, 400);
        assert_eq!(slide.height, 300);
        assert_eq!(slide.rgba_pixels.len(), slide.width * slide.height * 4);

        // Left half has a black rectangle; right half is uncolored paper cleared to white.
        assert_eq!(
            pixel_at(&slide.rgba_pixels, slide.width, 100, 150),
            [0, 0, 0, 255]
        );
        assert_eq!(
            pixel_at(&slide.rgba_pixels, slide.width, 300, 150),
            [255, 255, 255, 255]
        );

        // Full-slide RGB inversion flips black <-> white while preserving alpha.
        let inverted = invert::invert_rgb(&slide.rgba_pixels);
        assert_eq!(
            pixel_at(&inverted, slide.width, 100, 150),
            [255, 255, 255, 255]
        );
        assert_eq!(pixel_at(&inverted, slide.width, 300, 150), [0, 0, 0, 255]);

        let _ = fs::remove_file(&temp_path);
    }
}
