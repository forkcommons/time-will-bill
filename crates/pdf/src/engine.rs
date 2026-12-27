//! In-memory Typst world: bundled fonts, no file system, no network.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::Bytes;
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::Library;
use typst::{LibraryExt, World};
use typst_layout::PagedDocument;

use crate::error::PdfError;

pub(crate) const FONT_FILES: &[(&str, &[u8])] = &[
    (
        "NotoSans-Regular",
        include_bytes!("../fonts/NotoSans-Regular.ttf"),
    ),
    (
        "NotoSans-Bold",
        include_bytes!("../fonts/NotoSans-Bold.ttf"),
    ),
    (
        "NotoSerif-Regular",
        include_bytes!("../fonts/NotoSerif-Regular.ttf"),
    ),
    (
        "NotoSerif-Bold",
        include_bytes!("../fonts/NotoSerif-Bold.ttf"),
    ),
    (
        "NotoSansArabic-Regular",
        include_bytes!("../fonts/NotoSansArabic-Regular.ttf"),
    ),
    (
        "NotoSansArabic-Bold",
        include_bytes!("../fonts/NotoSansArabic-Bold.ttf"),
    ),
    (
        "NotoSansHebrew-Regular",
        include_bytes!("../fonts/NotoSansHebrew-Regular.ttf"),
    ),
    (
        "NotoSansHebrew-Bold",
        include_bytes!("../fonts/NotoSansHebrew-Bold.ttf"),
    ),
    (
        "NotoSans-Italic",
        include_bytes!("../fonts/NotoSans-Italic.ttf"),
    ),
    (
        "NotoSans-BoldItalic",
        include_bytes!("../fonts/NotoSans-BoldItalic.ttf"),
    ),
    (
        "NotoSerif-Italic",
        include_bytes!("../fonts/NotoSerif-Italic.ttf"),
    ),
    (
        "NotoSerif-BoldItalic",
        include_bytes!("../fonts/NotoSerif-BoldItalic.ttf"),
    ),
    (
        "NotoSansMono-Regular",
        include_bytes!("../fonts/NotoSansMono-Regular.ttf"),
    ),
    (
        "NotoSansMono-Bold",
        include_bytes!("../fonts/NotoSansMono-Bold.ttf"),
    ),
    (
        "NotoSansSymbols2-Regular",
        include_bytes!("../fonts/NotoSansSymbols2-Regular.ttf"),
    ),
];

struct FontSet {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static FONT_SET: OnceLock<FontSet> = OnceLock::new();
static LIBRARY: OnceLock<LazyHash<Library>> = OnceLock::new();

fn font_set() -> &'static FontSet {
    FONT_SET.get_or_init(|| {
        let mut fonts = Vec::new();
        for (name, data) in FONT_FILES {
            match Font::new(Bytes::new(*data), 0) {
                Some(font) => fonts.push(font),
                None => panic!("bundled font {name} is not a valid font"),
            }
        }
        let book = FontBook::from_fonts(fonts.iter());
        FontSet {
            book: LazyHash::new(book),
            fonts,
        }
    })
}

fn library() -> &'static LazyHash<Library> {
    LIBRARY.get_or_init(|| LazyHash::new(Library::default()))
}

fn file_id(path: &str) -> Option<FileId> {
    let vp = VirtualPath::new(path).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, vp).intern())
}

/// The world the Typst compiler sees. It only knows the files put into it.
pub(crate) struct DocWorld {
    main: FileId,
    main_source: Source,
    files: HashMap<FileId, Bytes>,
}

impl DocWorld {
    fn new(source: String, extra: Vec<(String, Vec<u8>)>) -> Result<Self, PdfError> {
        let main =
            file_id("main.typ").ok_or_else(|| PdfError::Invalid("bad main file path".into()))?;
        let main_source = Source::new(main, source);
        let mut files = HashMap::new();
        for (path, bytes) in extra {
            let id = file_id(&path)
                .ok_or_else(|| PdfError::Invalid(format!("bad file name: {path}")))?;
            files.insert(id, Bytes::new(bytes));
        }
        Ok(Self {
            main,
            main_source,
            files,
        })
    }
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        library()
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &font_set().book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            Ok(self.main_source.clone())
        } else {
            Err(FileError::NotFound(PathBuf::from("not a source file")))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.files
            .get(&id)
            .cloned()
            .ok_or_else(|| FileError::NotFound(PathBuf::from("not available")))
    }

    fn font(&self, index: usize) -> Option<Font> {
        font_set().fonts.get(index).cloned()
    }

    fn today(
        &self,
        _offset: Option<typst::foundations::Duration>,
    ) -> Option<typst::foundations::Datetime> {
        None
    }
}

/// Compile Typst source with the given virtual files. Never touches the file system.
pub(crate) fn compile_pages(
    source: String,
    extra: Vec<(String, Vec<u8>)>,
) -> Result<PagedDocument, PdfError> {
    let world = DocWorld::new(source, extra)?;
    let warned = typst::compile::<PagedDocument>(&world);
    match warned.output {
        Ok(doc) => Ok(doc),
        Err(diagnostics) => {
            let messages = diagnostics
                .iter()
                .map(|d| {
                    let mut text = d.message.to_string();
                    for hint in &d.hints {
                        text.push_str(" (");
                        text.push_str(&hint.v);
                        text.push(')');
                    }
                    text
                })
                .collect();
            Err(PdfError::Compile(messages))
        }
    }
}

/// Typst source plus the virtual files (name, bytes) it reads.
pub(crate) type BuiltDoc = (String, Vec<(String, Vec<u8>)>);

/// Export compiled pages to PDF bytes. `pdfa3` writes PDF/A-3b (needed for ZUGFeRD/Factur-X).
pub(crate) fn export_pdf(doc: &PagedDocument, pdfa3: bool) -> Result<Vec<u8>, PdfError> {
    let mut options = typst_pdf::PdfOptions::default();
    if pdfa3 {
        let standards = typst_pdf::PdfStandards::new(&[typst_pdf::PdfStandard::A_3b])
            .map_err(|e| PdfError::Pdf(e.message().to_string()))?;
        options.standards = standards;
        if let Some(dt) = now_utc() {
            options.timestamp = Some(typst_pdf::Timestamp::new_utc(dt));
        }
    }
    typst_pdf::pdf(doc, &options).map_err(|diagnostics| {
        let messages: Vec<String> = diagnostics.iter().map(|d| d.message.to_string()).collect();
        PdfError::Pdf(messages.join("; "))
    })
}

/// Current UTC time for PDF/A creation dates (PDF/A requires a date).
fn now_utc() -> Option<typst::foundations::Datetime> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    if month <= 2 {
        year += 1;
    }
    let hour = (rem / 3600) as u8;
    let minute = (rem % 3600 / 60) as u8;
    let second = (rem % 60) as u8;
    typst::foundations::Datetime::from_ymd_hms(year as i32, month, day, hour, minute, second)
}

/// Compile and export in one step.
pub(crate) fn compile_pdf(
    source: String,
    extra: Vec<(String, Vec<u8>)>,
    pdfa3: bool,
) -> Result<Vec<u8>, PdfError> {
    let doc = compile_pages(source, extra)?;
    export_pdf(&doc, pdfa3)
}

/// Compile and turn every page into a PNG picture (for the sample program and visual checks).
pub(crate) fn compile_png_pages(
    source: String,
    extra: Vec<(String, Vec<u8>)>,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    let doc = compile_pages(source, extra)?;
    let opts = typst_render::RenderOptions {
        pixel_per_pt: typst::utils::Scalar::new(pixel_per_pt.clamp(0.25, 4.0) as f64),
        ..Default::default()
    };
    let mut pages = Vec::new();
    for page in doc.pages() {
        let pixmap = typst_render::render(page, &opts);
        let width = pixmap.width();
        let height = pixmap.height();
        let data = pixmap.data();
        // tiny-skia stores premultiplied RGBA. White page background means alpha is
        // normally 255, but un-premultiply when a pixel is translucent.
        let mut rgba = Vec::with_capacity(data.len());
        for px in data.as_chunks::<4>().0 {
            let a = px[3] as u32;
            if a == 255 || a == 0 {
                rgba.extend_from_slice(px);
            } else {
                rgba.push(((px[0] as u32 * 255 + a / 2) / a).min(255) as u8);
                rgba.push(((px[1] as u32 * 255 + a / 2) / a).min(255) as u8);
                rgba.push(((px[2] as u32 * 255 + a / 2) / a).min(255) as u8);
                rgba.push(a as u8);
            }
        }
        let img = image::RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| PdfError::Pdf("page picture has wrong size".into()))?;
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| PdfError::Pdf(format!("PNG encode failed: {e}")))?;
        pages.push(out.into_inner());
    }
    Ok(pages)
}
