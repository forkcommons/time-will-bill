//! Join PDFs and pictures into one PDF, and attach an XML file (PDF/A-3, ZUGFeRD/Factur-X).

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::error::PdfError;
use crate::model::{ImageData, ImageFormat};

/// One file to put behind a bill: a PDF or a picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Receipt {
    Pdf(Vec<u8>),
    Image(ImageData),
}

/// How the attached XML relates to the PDF. Factur-X/ZUGFeRD uses `Alternative` (the XML is
/// an alternative representation of the document). The old Python code used `Data`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XmlRelationship {
    #[default]
    Alternative,
    Data,
    Source,
    Supplement,
}

impl XmlRelationship {
    fn pdf_name(self) -> &'static str {
        match self {
            XmlRelationship::Alternative => "Alternative",
            XmlRelationship::Data => "Data",
            XmlRelationship::Source => "Source",
            XmlRelationship::Supplement => "Supplement",
        }
    }
}

/// Options for [`embed_xml`].
#[derive(Clone, Debug, PartialEq)]
pub struct XmlEmbed {
    /// Name inside the PDF, e.g. `factur-x.xml`.
    pub file_name: String,
    /// MIME type, e.g. `text/xml`.
    pub mime_type: String,
    pub relationship: XmlRelationship,
    pub description: Option<String>,
    /// Add PDF/A-3b identification (XMP `pdfaid`) and an sRGB output intent when missing.
    pub pdfa3: bool,
    /// Add the Factur-X XMP fields and PDF/A extension schema declaration.
    pub facturx: bool,
    /// Factur-X conformance level written to XMP (`EN 16931`, `BASIC`, ...).
    pub conformance_level: String,
}

impl Default for XmlEmbed {
    fn default() -> Self {
        Self {
            file_name: "factur-x.xml".into(),
            mime_type: "text/xml".into(),
            relationship: XmlRelationship::Alternative,
            description: Some("Factur-X invoice".into()),
            pdfa3: true,
            facturx: true,
            conformance_level: "EN 16931".into(),
        }
    }
}

const SRGB_ICC: &[u8] = include_bytes!("../assets/sRGB-v2-nano.icc");

fn err(e: impl std::fmt::Display) -> PdfError {
    PdfError::PdfEdit(e.to_string())
}

/// Append PDFs and pictures behind `base`. Pictures become one page each (PNG/JPEG pages
/// are sized at 150 dpi, like the old receipts; SVG gets an A4 page).
pub fn append_receipts(base: &[u8], receipts: &[Receipt]) -> Result<Vec<u8>, PdfError> {
    if receipts.is_empty() {
        return Ok(base.to_vec());
    }
    let mut out =
        Document::load_mem(base).map_err(|e| PdfError::PdfEdit(format!("base PDF: {e}")))?;
    if out.is_encrypted() {
        return Err(PdfError::PdfEdit("base PDF is encrypted".into()));
    }
    for receipt in receipts {
        let pdf_bytes = match receipt {
            Receipt::Pdf(bytes) => bytes.clone(),
            Receipt::Image(image) => image_to_pdf_page(image)?,
        };
        let mut src = Document::load_mem(&pdf_bytes)
            .map_err(|e| PdfError::PdfEdit(format!("receipt PDF: {e}")))?;
        if src.is_encrypted() {
            return Err(PdfError::PdfEdit("receipt PDF is encrypted".into()));
        }
        merge_document(&mut out, &mut src)?;
    }
    let mut buf = Vec::new();
    out.save_to(&mut buf)
        .map_err(|e| PdfError::PdfEdit(e.to_string()))?;
    Ok(buf)
}

fn image_to_pdf_page(image: &ImageData) -> Result<Vec<u8>, PdfError> {
    let (w_pt, h_pt, source, file_name, bytes) = match image.format {
        ImageFormat::Png | ImageFormat::Jpg => {
            let decoded = image::load_from_memory(&image.bytes)
                .map_err(|e| PdfError::Invalid(format!("picture cannot be read: {e}")))?;
            let (w, h) = (decoded.width(), decoded.height());
            if w == 0 || h == 0 {
                return Err(PdfError::Invalid("picture is empty".into()));
            }
            if (w as u64) * (h as u64) > 50_000_000 {
                return Err(PdfError::Invalid("picture is too large".into()));
            }
            let w_pt = w as f32 / 150.0 * 72.0;
            let h_pt = h as f32 / 150.0 * 72.0;
            let ext = if image.format == ImageFormat::Png {
                "png"
            } else {
                "jpg"
            };
            let name = format!("img/receipt.{ext}");
            let source = format!(
                "#set page(width: {w_pt:.3}pt, height: {h_pt:.3}pt, margin: 0pt, fill: white)\n#image(\"{name}\", width: 100%, height: 100%, fit: \"stretch\")\n"
            );
            (w_pt, h_pt, source, name, image.bytes.clone())
        }
        ImageFormat::Svg => {
            let (w_pt, h_pt) = crate::model::PageSize::A4.points();
            let name = "img/receipt.svg".to_string();
            let source = format!(
                "#set page(width: {w_pt:.3}pt, height: {h_pt:.3}pt, margin: 10mm, fill: white)\n#image(\"{name}\", width: 100%, height: 100%, fit: \"contain\")\n"
            );
            (w_pt, h_pt, source, name, image.bytes.clone())
        }
    };
    let _ = (w_pt, h_pt);
    crate::engine::compile_pdf(source, vec![(file_name, bytes)], false)
}

fn merge_document(out: &mut Document, src: &mut Document) -> Result<(), PdfError> {
    // Resolve inherited page attributes before the page leaves its old page tree.
    let old_page_ids: Vec<ObjectId> = src.get_pages().into_values().collect();
    if old_page_ids.is_empty() {
        return Err(PdfError::PdfEdit("receipt PDF has no pages".into()));
    }
    for page_id in &old_page_ids {
        let page_dict = src.get_dictionary(*page_id).map_err(err)?.clone();
        let mut resolved = page_dict.clone();
        for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
            if !resolved.has(key) {
                let mut parent = page_dict.get(b"Parent").and_then(Object::as_reference).ok();
                let mut depth = 0;
                while let Some(pid) = parent {
                    if depth > 32 {
                        break;
                    }
                    depth += 1;
                    match src.get_dictionary(pid) {
                        Ok(pd) => {
                            if let Ok(val) = pd.get(key) {
                                resolved.set(key.to_vec(), val.clone());
                                break;
                            }
                            parent = pd.get(b"Parent").and_then(Object::as_reference).ok();
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        src.objects.insert(*page_id, Object::Dictionary(resolved));
    }

    let start = out.max_id + 1;
    src.renumber_objects_with(start);
    let page_ids: Vec<ObjectId> = src.get_pages().into_values().collect();
    for (id, obj) in &src.objects {
        out.objects.insert(*id, obj.clone());
    }
    out.max_id = out.max_id.max(src.max_id);

    let catalog_id = out
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| PdfError::PdfEdit("base PDF has no catalog".into()))?;
    let pages_ref = out
        .get_dictionary(catalog_id)
        .map_err(err)?
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|_| PdfError::PdfEdit("base PDF has no page tree".into()))?;

    let (mut kids, mut count) = {
        let pages = out.get_dictionary(pages_ref).map_err(err)?;
        let kids = match pages.get(b"Kids") {
            Ok(Object::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let count = pages.get(b"Count").and_then(|o| o.as_i64()).unwrap_or(0);
        (kids, count)
    };

    for page_id in page_ids {
        if let Ok(Object::Dictionary(page)) = out.get_object_mut(page_id) {
            page.set("Parent", Object::Reference(pages_ref));
        }
        kids.push(Object::Reference(page_id));
        count += 1;
    }
    let pages = out.get_dictionary_mut(pages_ref).map_err(err)?;
    pages.set("Kids", Object::Array(kids));
    pages.set("Count", Object::Integer(count));
    Ok(())
}

// ---------------------------------------------------------------------------
// embed_xml
// ---------------------------------------------------------------------------

fn pdf_text_object(text: &str) -> Object {
    if text.is_ascii() {
        Object::String(text.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut out = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_be_bytes());
        }
        Object::String(out, StringFormat::Hexadecimal)
    }
}

fn ensure_child_dict(doc: &mut Document, parent: &mut Dictionary, key: &[u8]) -> ObjectId {
    if let Ok(Object::Reference(id)) = parent.get(key) {
        return *id;
    }
    let child = match parent.get(key) {
        Ok(Object::Dictionary(dict)) => dict.clone(),
        _ => Dictionary::new(),
    };
    let id = doc.add_object(Object::Dictionary(child));
    parent.set(key.to_vec(), Object::Reference(id));
    id
}

fn read_xmp(doc: &Document, catalog: &Dictionary) -> Option<String> {
    let id = catalog
        .get(b"Metadata")
        .and_then(Object::as_reference)
        .ok()?;
    let stream = doc.get_object(id).ok()?.as_stream().ok()?;
    let bytes = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    String::from_utf8(bytes).ok()
}

const XMP_MINIMAL: &str = concat!(
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>",
    "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">",
    "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
    "</rdf:RDF></x:xmpmeta>",
    "<?xpacket end=\"w\"?>"
);

fn pdfaid_description() -> &'static str {
    "<rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\
     <pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>\
     </rdf:Description>"
}

fn facturx_description(file_name: &str, level: &str) -> String {
    format!(
        "<rdf:Description rdf:about=\"\" xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\">\
         <fx:DocumentType>INVOICE</fx:DocumentType>\
         <fx:DocumentFileName>{}</fx:DocumentFileName>\
         <fx:Version>1.0</fx:Version>\
         <fx:ConformanceLevel>{}</fx:ConformanceLevel>\
         </rdf:Description>",
        xml_escape(file_name),
        xml_escape(level)
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn facturx_extension_schema() -> &'static str {
    "<rdf:Description rdf:about=\"\" \
     xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" \
     xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" \
     xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\
     <pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\
     <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\
     <pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>\
     <pdfaSchema:prefix>fx</pdfaSchema:prefix>\
     <pdfaSchema:property><rdf:Seq>\
     <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Name of the embedded XML invoice file</pdfaProperty:description></rdf:li>\
     <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Document type (INVOICE)</pdfaProperty:description></rdf:li>\
     <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Factur-X version</pdfaProperty:description></rdf:li>\
     <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Factur-X conformance level</pdfaProperty:description></rdf:li>\
     </rdf:Seq></pdfaSchema:property></rdf:li></rdf:Bag></pdfaExtension:schemas>\
     </rdf:Description>"
}

fn inject_xmp(xmp: &str, extra: &[String]) -> String {
    let mut result = xmp.to_string();
    for desc in extra {
        if desc.contains("fx:DocumentType") && result.contains("fx:DocumentType") {
            continue;
        }
        if desc.contains("pdfaid:part") && result.contains("pdfaid:part") {
            continue;
        }
        if desc.contains("Factur-X PDFA Extension Schema") {
            if result.contains("Factur-X PDFA Extension Schema") {
                continue;
            }
            // Add the Factur-X schema entry to the existing pdfaExtension:schemas bag,
            // or add the whole description when there is no bag yet.
            if let Some(start) = result.find("<pdfaExtension:schemas>") {
                if let Some(rel_end) = result[start..].find("</rdf:Bag>") {
                    if let (Some(bag_open), Some(bag_close)) =
                        (desc.find("<rdf:Bag>"), desc.rfind("</rdf:Bag>"))
                    {
                        let inner = &desc[bag_open + "<rdf:Bag>".len()..bag_close];
                        result.insert_str(start + rel_end, inner);
                        continue;
                    }
                }
            }
        }
        if let Some(pos) = result.rfind("</rdf:RDF>") {
            result.insert_str(pos, desc);
            result.insert_str(pos + desc.len(), "\n");
        } else {
            result = format!(
                "{}{}{}",
                XMP_MINIMAL.trim_end_matches("<?xpacket end=\"w\"?>"),
                desc,
                "<?xpacket end=\"w\"?>"
            );
        }
    }
    result
}

/// Attach an XML file to a PDF (ZUGFeRD / Factur-X) and write PDF/A-3b identification.
///
/// For a bill made by Typst, set [`Look::pdfa3`] so Typst writes full PDF/A-3b first; this
/// function then adds the attachment and Factur-X XMP. On other PDFs it adds the missing
/// PDF/A-3 identification and sRGB output intent with lopdf.
pub fn embed_xml(pdf: &[u8], xml: &[u8], options: &XmlEmbed) -> Result<Vec<u8>, PdfError> {
    let mut doc = Document::load_mem(pdf).map_err(|e| PdfError::PdfEdit(format!("PDF: {e}")))?;
    if doc.is_encrypted() {
        return Err(PdfError::PdfEdit("PDF is encrypted".into()));
    }
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| PdfError::PdfEdit("PDF has no catalog".into()))?;

    // 1. Embedded file stream.
    let mut ef_dict = Dictionary::new();
    ef_dict.set("Type", Object::Name(b"EmbeddedFile".to_vec()));
    ef_dict.set(
        "Subtype",
        Object::Name(options.mime_type.as_bytes().to_vec()),
    );
    let mut params = Dictionary::new();
    params.set("Size", Object::Integer(xml.len() as i64));
    ef_dict.set("Params", Object::Dictionary(params));
    let ef_id = doc.add_object(Stream::new(ef_dict, xml.to_vec()));

    // 2. File specification.
    let mut filespec = Dictionary::new();
    filespec.set("Type", Object::Name(b"Filespec".to_vec()));
    filespec.set("F", pdf_text_object(&options.file_name));
    filespec.set("UF", pdf_text_object(&options.file_name));
    if let Some(desc) = &options.description {
        filespec.set("Desc", pdf_text_object(desc));
    }
    filespec.set(
        "AFRelationship",
        Object::Name(options.relationship.pdf_name().as_bytes().to_vec()),
    );
    let mut ef = Dictionary::new();
    ef.set("F", Object::Reference(ef_id));
    ef.set("UF", Object::Reference(ef_id));
    filespec.set("EF", Object::Dictionary(ef));
    let filespec_id = doc.add_object(Object::Dictionary(filespec));

    // 3. Catalog /AF and /Names/EmbeddedFiles.
    {
        let mut catalog = doc.get_dictionary(catalog_id).map_err(err)?.clone();
        match catalog.get_mut(b"AF") {
            Ok(Object::Array(arr)) => arr.push(Object::Reference(filespec_id)),
            _ => {
                catalog.set("AF", Object::Array(vec![Object::Reference(filespec_id)]));
            }
        }
        let names_id = ensure_child_dict(&mut doc, &mut catalog, b"Names");
        let mut names = doc.get_dictionary(names_id).map_err(err)?.clone();
        let embedded_id = ensure_child_dict(&mut doc, &mut names, b"EmbeddedFiles");
        doc.objects.insert(names_id, Object::Dictionary(names));
        let mut embedded = doc.get_dictionary(embedded_id).map_err(err)?.clone();
        let list = match embedded.get(b"Names") {
            Ok(Object::Array(arr)) => arr.clone(),
            _ => Vec::new(),
        };
        let mut filtered: Vec<Object> = Vec::with_capacity(list.len() + 2);
        let mut i = 0;
        while i + 1 < list.len() {
            let is_same = list[i]
                .as_str()
                .map(|s| s == options.file_name.as_bytes())
                .unwrap_or(false);
            if !is_same {
                filtered.push(list[i].clone());
                filtered.push(list[i + 1].clone());
            }
            i += 2;
        }
        filtered.push(pdf_text_object(&options.file_name));
        filtered.push(Object::Reference(filespec_id));
        embedded.set("Names", Object::Array(filtered));
        doc.objects
            .insert(embedded_id, Object::Dictionary(embedded));
        doc.objects.insert(catalog_id, Object::Dictionary(catalog));
    }

    // 4. XMP metadata (PDF/A-3b + Factur-X).
    let catalog = doc.get_dictionary(catalog_id).map_err(err)?.clone();
    let existing_xmp = read_xmp(&doc, &catalog);
    let mut extra = Vec::new();
    if options.pdfa3 {
        extra.push(pdfaid_description().to_string());
    }
    if options.facturx {
        extra.push(facturx_description(
            &options.file_name,
            &options.conformance_level,
        ));
        extra.push(facturx_extension_schema().to_string());
    }
    let base_xmp = existing_xmp.unwrap_or_else(|| XMP_MINIMAL.to_string());
    let new_xmp = inject_xmp(&base_xmp, &extra);
    let mut meta_dict = Dictionary::new();
    meta_dict.set("Type", Object::Name(b"Metadata".to_vec()));
    meta_dict.set("Subtype", Object::Name(b"XML".to_vec()));
    let meta_id = doc.add_object(Stream::new(meta_dict, new_xmp.into_bytes()));
    doc.get_dictionary_mut(catalog_id)
        .map_err(err)?
        .set("Metadata", Object::Reference(meta_id));

    // 5. sRGB output intent for PDF/A-3.
    if options.pdfa3 {
        let catalog = doc.get_dictionary(catalog_id).map_err(err)?;
        let has_intent =
            matches!(catalog.get(b"OutputIntents"), Ok(Object::Array(a)) if !a.is_empty());
        if !has_intent {
            let mut icc_dict = Dictionary::new();
            icc_dict.set("N", Object::Integer(3));
            let icc_id = doc.add_object(Stream::new(icc_dict, SRGB_ICC.to_vec()));
            let mut intent = Dictionary::new();
            intent.set("Type", Object::Name(b"OutputIntent".to_vec()));
            intent.set("S", Object::Name(b"GTS_PDFA1".to_vec()));
            intent.set(
                "OutputConditionIdentifier",
                pdf_text_object("sRGB IEC61966-2.1"),
            );
            intent.set("Info", pdf_text_object("sRGB IEC61966-2.1"));
            intent.set("OutputCondition", pdf_text_object("sRGB IEC61966-2.1"));
            intent.set("RegistryName", pdf_text_object("http://www.color.org"));
            intent.set("DestOutputProfile", Object::Reference(icc_id));
            let intent_id = doc.add_object(Object::Dictionary(intent));
            doc.get_dictionary_mut(catalog_id).map_err(err)?.set(
                "OutputIntents",
                Object::Array(vec![Object::Reference(intent_id)]),
            );
        }
    }

    let mut buf = Vec::new();
    doc.save_to(&mut buf)
        .map_err(|e| PdfError::PdfEdit(e.to_string()))?;
    Ok(buf)
}
