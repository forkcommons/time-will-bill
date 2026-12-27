//! PDF/A-3 helpers for Factur-X / ZUGFeRD invoices.

use lopdf::{Dictionary, Document, Object, Stream, StringFormat};

pub const PDFA_PART: &str = "3";
pub const PDFA_CONFORMANCE: &str = "B";
pub const PDFA_NS: &str = "http://www.aiim.org/pdfa/ns/id/";
pub const PDFA_EXTENSION_NS: &str = "http://www.aiim.org/pdfa/ns/extension/";
pub const PDFA_SCHEMA_NS: &str = "http://www.aiim.org/pdfa/ns/schema#";
pub const PDFA_PROPERTY_NS: &str = "http://www.aiim.org/pdfa/ns/property#";
pub const FACTURX_XMP_NS: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";
pub const FACTURX_EMBEDDED_FILENAME: &str = "factur-x.xml";
pub const OUTPUT_INTENT_SUBTYPE: &str = "GTS_PDFA1";
pub const OUTPUT_INTENT_REGISTRY: &str = "http://www.color.org";
pub const OUTPUT_INTENT_INFO: &str = "sRGB IEC61966-2.1";

/// A minimal sRGB ICC profile that satisfies the PDF/A-3 requirement.
pub fn minimal_srgb_icc_profile() -> Vec<u8> {
    let mut header = vec![0u8; 128];
    header[4..8].copy_from_slice(b"lcms");
    header[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
    header[12..16].copy_from_slice(b"mntr");
    header[16..20].copy_from_slice(b"RGB ");
    header[20..24].copy_from_slice(b"XYZ ");
    for (i, v) in [2024u16, 1, 1, 0, 0, 0].iter().enumerate() {
        header[24 + i * 2..26 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    header[36..40].copy_from_slice(b"acsp");
    header[40..44].copy_from_slice(b"MSFT");
    header[64..68].copy_from_slice(&0u32.to_be_bytes());
    header[68..72].copy_from_slice(&((0.9642f64 * 65536.0) as i32).to_be_bytes());
    header[72..76].copy_from_slice(&((1.0f64 * 65536.0) as i32).to_be_bytes());
    header[76..80].copy_from_slice(&((0.8249f64 * 65536.0) as i32).to_be_bytes());
    header[80..84].copy_from_slice(b"lcms");

    let xyz_tag = |x: f64, y: f64, z: f64| -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"XYZ ");
        data.extend_from_slice(&[0u8; 4]);
        data.extend_from_slice(&((x * 65536.0) as i32).to_be_bytes());
        data.extend_from_slice(&((y * 65536.0) as i32).to_be_bytes());
        data.extend_from_slice(&((z * 65536.0) as i32).to_be_bytes());
        data
    };
    let curv_tag = |gamma: f64| -> Vec<u8> {
        let val = (gamma * 256.0) as u16;
        let mut data = Vec::new();
        data.extend_from_slice(b"curv");
        data.extend_from_slice(&[0u8; 4]);
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&val.to_be_bytes());
        data.extend_from_slice(&[0u8, 0u8]);
        data
    };
    let desc_tag = |text: &str| -> Vec<u8> {
        let mut ascii = text.as_bytes().to_vec();
        ascii.push(0);
        let mut data = Vec::new();
        data.extend_from_slice(b"desc");
        data.extend_from_slice(&[0u8; 4]);
        data.extend_from_slice(&(ascii.len() as u32).to_be_bytes());
        data.extend_from_slice(&ascii);
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&0u16.to_be_bytes());
        data.extend_from_slice(&[0u8; 67]);
        while data.len() % 4 != 0 {
            data.push(0);
        }
        data
    };
    let text_tag = |text: &str| -> Vec<u8> {
        let mut ascii = text.as_bytes().to_vec();
        ascii.push(0);
        let mut data = Vec::new();
        data.extend_from_slice(b"text");
        data.extend_from_slice(&[0u8; 4]);
        data.extend_from_slice(&ascii);
        while data.len() % 4 != 0 {
            data.push(0);
        }
        data
    };

    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc_tag("sRGB IEC61966-2.1")),
        (b"wtpt", xyz_tag(0.9505, 1.0, 1.0890)),
        (b"rXYZ", xyz_tag(0.4124, 0.2126, 0.0193)),
        (b"gXYZ", xyz_tag(0.3576, 0.7152, 0.1192)),
        (b"bXYZ", xyz_tag(0.1805, 0.0722, 0.9505)),
        (b"rTRC", curv_tag(2.2)),
        (b"gTRC", curv_tag(2.2)),
        (b"bTRC", curv_tag(2.2)),
        (b"cprt", text_tag("No copyright, use freely")),
    ];
    let count = tags.len() as u32;
    let table_size = 4 + tags.len() * 12;
    let mut data_offset = 128 + table_size;
    let mut table = count.to_be_bytes().to_vec();
    let mut payload: Vec<u8> = Vec::new();
    for (sig, data) in &tags {
        table.extend_from_slice(*sig);
        table.extend_from_slice(&(data_offset as u32).to_be_bytes());
        table.extend_from_slice(&(data.len() as u32).to_be_bytes());
        payload.extend_from_slice(data);
        while !payload.len().is_multiple_of(4) {
            payload.push(0);
        }
        data_offset = 128 + table_size + payload.len();
    }
    let mut profile = header;
    profile.extend_from_slice(&table);
    profile.extend_from_slice(&payload);
    let size = profile.len() as u32;
    profile[0..4].copy_from_slice(&size.to_be_bytes());
    profile
}

/// The sRGB ICC profile bytes. `override_path` is the old `INVOICE_SRGB_ICC_PATH`.
pub fn srgb_icc_profile_bytes(override_path: Option<&str>) -> Vec<u8> {
    if let Some(path) = override_path.map(str::trim).filter(|p| !p.is_empty())
        && let Ok(bytes) = std::fs::read(path)
    {
        return bytes;
    }
    minimal_srgb_icc_profile()
}

/// Return the pdfaExtension:schemas RDF block declaring the fx: namespace properties.
pub fn facturx_pdfa_extension_schema_xml() -> String {
    format!(
        r#"<rdf:Description rdf:about=""
        xmlns:pdfaExtension="{PDFA_EXTENSION_NS}"
        xmlns:pdfaSchema="{PDFA_SCHEMA_NS}"
        xmlns:pdfaProperty="{PDFA_PROPERTY_NS}">
      <pdfaExtension:schemas>
        <rdf:Bag>
          <rdf:li rdf:parseType="Resource">
            <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>
            <pdfaSchema:namespaceURI>{FACTURX_XMP_NS}</pdfaSchema:namespaceURI>
            <pdfaSchema:prefix>fx</pdfaSchema:prefix>
            <pdfaSchema:property>
              <rdf:Seq>
                <rdf:li rdf:parseType="Resource">
                  <pdfaProperty:name>DocumentFileName</pdfaProperty:name>
                  <pdfaProperty:valueType>Text</pdfaProperty:valueType>
                  <pdfaProperty:category>external</pdfaProperty:category>
                  <pdfaProperty:description>Name of the embedded XML invoice file</pdfaProperty:description>
                </rdf:li>
                <rdf:li rdf:parseType="Resource">
                  <pdfaProperty:name>DocumentType</pdfaProperty:name>
                  <pdfaProperty:valueType>Text</pdfaProperty:valueType>
                  <pdfaProperty:category>external</pdfaProperty:category>
                  <pdfaProperty:description>Document type (INVOICE)</pdfaProperty:description>
                </rdf:li>
                <rdf:li rdf:parseType="Resource">
                  <pdfaProperty:name>Version</pdfaProperty:name>
                  <pdfaProperty:valueType>Text</pdfaProperty:valueType>
                  <pdfaProperty:category>external</pdfaProperty:category>
                  <pdfaProperty:description>Factur-X version</pdfaProperty:description>
                </rdf:li>
                <rdf:li rdf:parseType="Resource">
                  <pdfaProperty:name>ConformanceLevel</pdfaProperty:name>
                  <pdfaProperty:valueType>Text</pdfaProperty:valueType>
                  <pdfaProperty:category>external</pdfaProperty:category>
                  <pdfaProperty:description>Factur-X conformance level</pdfaProperty:description>
                </rdf:li>
              </rdf:Seq>
            </pdfaSchema:property>
          </rdf:li>
        </rdf:Bag>
      </pdfaExtension:schemas>
    </rdf:Description>"#
    )
}

/// Return the Factur-X XMP RDF description block for a profile name (`EN 16931` when unknown).
pub fn facturx_rdf_description_with(conformance_level: &str) -> String {
    let level = if conformance_level.trim().is_empty() {
        "EN 16931"
    } else {
        conformance_level.trim()
    };
    format!(
        r#"<rdf:Description rdf:about="" xmlns:fx="{FACTURX_XMP_NS}"><fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{FACTURX_EMBEDDED_FILENAME}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>{level}</fx:ConformanceLevel></rdf:Description>"#
    )
}

/// Return the Factur-X XMP RDF description block of the EN 16931 profile.
pub fn facturx_rdf_description() -> String {
    facturx_rdf_description_with("EN 16931")
}

/// Return PDF/A identification RDF description.
pub fn pdfaid_rdf_description() -> String {
    format!(
        r#"<rdf:Description rdf:about="" xmlns:pdfaid="{PDFA_NS}"><pdfaid:part>{PDFA_PART}</pdfaid:part><pdfaid:conformance>{PDFA_CONFORMANCE}</pdfaid:conformance></rdf:Description>"#
    )
}

/// Insert RDF Description blocks before `</rdf:RDF>` if not already present.
pub fn inject_rdf_descriptions(xmp: &str, descriptions: &[String]) -> String {
    let mut result = xmp.to_owned();
    for desc in descriptions {
        if desc.contains("fx:DocumentType") && result.contains("fx:DocumentType") {
            continue;
        }
        if desc.contains("pdfaid:part") && result.contains("pdfaid:part") {
            continue;
        }
        if desc.contains("pdfaExtension:schemas") && result.contains("pdfaExtension:schemas") {
            continue;
        }
        if let Some(pos) = result.rfind("</rdf:RDF>") {
            result.insert_str(pos, desc);
            result.insert_str(pos + desc.len(), "\n    ");
        }
    }
    result
}

fn pdf_text(text: &str) -> Object {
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

const XMP_MINIMAL: &str = "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";

/// Add sRGB OutputIntent with embedded ICC if the catalog has none.
pub fn apply_output_intent(doc: &mut Document) -> std::result::Result<(), String> {
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| "PDF has no catalog".to_owned())?;
    let has_intent = matches!(
        doc.get_dictionary(catalog_id).map_err(|e| e.to_string())?.get(b"OutputIntents"),
        Ok(Object::Array(a)) if !a.is_empty()
    );
    if has_intent {
        return Ok(());
    }
    let icc = srgb_icc_profile_bytes(None);
    let mut icc_dict = Dictionary::new();
    icc_dict.set("N", Object::Integer(3));
    let icc_id = doc.add_object(Stream::new(icc_dict, icc));
    let mut intent = Dictionary::new();
    intent.set("Type", Object::Name(b"OutputIntent".to_vec()));
    intent.set("S", Object::Name(OUTPUT_INTENT_SUBTYPE.as_bytes().to_vec()));
    intent.set("OutputConditionIdentifier", pdf_text(OUTPUT_INTENT_INFO));
    intent.set("Info", pdf_text(OUTPUT_INTENT_INFO));
    intent.set("OutputCondition", pdf_text("sRGB IEC61966-2.1"));
    intent.set("RegistryName", pdf_text(OUTPUT_INTENT_REGISTRY));
    intent.set("DestOutputProfile", Object::Reference(icc_id));
    let intent_id = doc.add_object(Object::Dictionary(intent));
    doc.get_dictionary_mut(catalog_id)
        .map_err(|e| e.to_string())?
        .set(
            "OutputIntents",
            Object::Array(vec![Object::Reference(intent_id)]),
        );
    Ok(())
}

/// Ensure PDF has XMP metadata synced with docinfo when possible.
pub fn apply_pdfa3_metadata(
    doc: &mut Document,
    include_facturx: bool,
    pdfa3: bool,
) -> std::result::Result<(), String> {
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| "PDF has no catalog".to_owned())?;
    let catalog = doc
        .get_dictionary(catalog_id)
        .map_err(|e| e.to_string())?
        .clone();
    let existing = read_xmp(doc, &catalog).unwrap_or_else(|| XMP_MINIMAL.to_owned());
    let mut descriptions = Vec::new();
    if pdfa3 {
        descriptions.push(pdfaid_rdf_description());
    }
    if include_facturx {
        descriptions.push(facturx_rdf_description());
        descriptions.push(facturx_pdfa_extension_schema_xml());
    }
    if descriptions.is_empty() {
        return Ok(());
    }
    let xmp = inject_rdf_descriptions(&existing, &descriptions);
    let mut meta = Dictionary::new();
    meta.set("Type", Object::Name(b"Metadata".to_vec()));
    meta.set("Subtype", Object::Name(b"XML".to_vec()));
    let id = doc.add_object(Stream::new(meta, xmp.into_bytes()));
    doc.get_dictionary_mut(catalog_id)
        .map_err(|e| e.to_string())?
        .set("Metadata", Object::Reference(id));
    Ok(())
}

/// Normalize PDF to PDF/A-3b by adding identification XMP and an output intent.
/// Returns `(new_pdf_bytes, None)` on success, or `(original_pdf_bytes, error_message)`.
pub fn convert_to_pdfa3(pdf_bytes: &[u8]) -> (Vec<u8>, Option<String>) {
    let mut doc = match Document::load_mem(pdf_bytes) {
        Ok(d) => d,
        Err(e) => return (pdf_bytes.to_vec(), Some(format!("Invalid PDF: {e}"))),
    };
    let include_fx = {
        let mut found = false;
        if let Ok(catalog_id) = doc.trailer.get(b"Root").and_then(Object::as_reference)
            && let Ok(catalog) = doc.get_dictionary(catalog_id)
        {
            if let Some(xmp) = read_xmp(&doc, catalog)
                && (xmp.contains("fx:DocumentType") || xmp.to_lowercase().contains("factur-x"))
            {
                found = true;
            }
            if let Ok(names) = catalog.get(b"Names")
                && let Ok(names) = names.as_reference()
                && let Ok(names) = doc.get_dictionary(names)
                && let Ok(ef) = names.get(b"EmbeddedFiles")
                && let Ok(ef) = ef.as_reference()
                && let Ok(ef) = doc.get_dictionary(ef)
                && let Ok(names) = ef.get(b"Names")
                && let Ok(arr) = names.as_array()
                && arr
                    .iter()
                    .any(|o| o.as_str().ok() == Some(FACTURX_EMBEDDED_FILENAME.as_bytes()))
            {
                found = true;
            }
        }
        found
    };
    if let Err(e) = apply_pdfa3_metadata(&mut doc, include_fx, true) {
        return (
            pdf_bytes.to_vec(),
            Some(format!("PDF/A-3 conversion failed: {e}")),
        );
    }
    if let Err(e) = apply_output_intent(&mut doc) {
        return (
            pdf_bytes.to_vec(),
            Some(format!("PDF/A-3 conversion failed: {e}")),
        );
    }
    let mut out = Vec::new();
    match doc.save_to(&mut out) {
        Ok(_) => (out, None),
        Err(e) => (
            pdf_bytes.to_vec(),
            Some(format!("PDF/A-3 conversion failed: {e}")),
        ),
    }
}
