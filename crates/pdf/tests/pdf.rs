use std::io::Cursor;

use twb_pdf::*;

fn seller() -> Party {
    Party {
        name: "Northwind Studio Ltd".into(),
        address: "12 Harbour Road\nBristol BS1 4AA\nUnited Kingdom".into(),
        tax_id: Some("GB123456789".into()),
        vat_number: Some("GB123456789".into()),
        registration_number: Some("11223344".into()),
        email: Some("billing@northwind.example".into()),
        phone: Some("+44 117 555 0100".into()),
        website: Some("northwind.example".into()),
        country: Some("GB".into()),
        ..Default::default()
    }
}

fn buyer() -> Party {
    Party {
        name: "Bluebird Bakery".into(),
        address: "8 Market Street\nBristol BS1 1JQ".into(),
        tax_id: Some("GB987654321".into()),
        email: Some("accounts@bluebird.example".into()),
        ..Default::default()
    }
}

fn bill() -> BillDoc {
    let mut doc = BillDoc::invoice("2026-0042", seller(), buyer());
    doc.issue_date = "26 December 2026".into();
    doc.due_date = Some("25 January 2027".into());
    doc.currency = "EUR".into();
    doc.lines = vec![
        BillLine {
            description: "Design work — landing page".into(),
            quantity: Some("12.50".into()),
            unit_price: Some("95.00".into()),
            amount: "1 187.50".into(),
            kind: "time".into(),
            ..Default::default()
        },
        BillLine {
            description: "Hosting and backups".into(),
            quantity: Some("1".into()),
            unit_price: Some("45.00".into()),
            amount: "45.00".into(),
            kind: "manual".into(),
            ..Default::default()
        },
    ];
    doc.subtotal = Some("1 232.50".into());
    doc.taxes = vec![TaxLine {
        label: None,
        rate: Some("19".into()),
        amount: "234.18".into(),
        ..Default::default()
    }];
    doc.total = "1 466.68".into();
    doc
}

fn pdf_doc(bytes: &[u8]) -> lopdf::Document {
    lopdf::Document::load_mem(bytes).expect("PDF bytes load")
}

fn page_count(bytes: &[u8]) -> usize {
    pdf_doc(bytes).get_pages().len()
}

fn page_size_pt(bytes: &[u8], page: u32) -> (f32, f32) {
    let doc = pdf_doc(bytes);
    let id = *doc.get_pages().get(&page).expect("page exists");
    let dict = doc.get_dictionary(id).expect("page dict");
    let media = dict.get(b"MediaBox").expect("MediaBox");
    let arr = match media {
        lopdf::Object::Array(a) => a.clone(),
        lopdf::Object::Reference(r) => doc.get_object(*r).unwrap().as_array().unwrap().clone(),
        other => panic!("unexpected MediaBox {other:?}"),
    };
    let nums: Vec<f32> = arr
        .iter()
        .map(|o| o.as_float().unwrap_or_else(|_| o.as_i64().unwrap() as f32))
        .collect();
    (nums[2] - nums[0], nums[3] - nums[1])
}

fn tiny_png(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, _| {
        if x < w / 2 {
            image::Rgb(color)
        } else {
            image::Rgb([250, 250, 250])
        }
    });
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

fn tiny_jpg(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |_, _| image::Rgb(color));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}

fn logo_svg() -> Vec<u8> {
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80" viewBox="0 0 200 80"><rect x="4" y="4" width="72" height="72" rx="14" fill="#1B4D89"/><path d="M20 24 h40 M20 40 h40 M20 56 h24" stroke="#fff" stroke-width="8" stroke-linecap="round"/></svg>"##.to_vec()
}

fn assert_pdf(bytes: &[u8]) {
    assert!(bytes.starts_with(b"%PDF-"), "PDF header missing");
    assert!(bytes.len() > 500, "PDF too small: {}", bytes.len());
}

#[test]
fn bills_render_in_every_page_size() {
    let doc = bill();
    let look = Look::new(LookPreset::Modern);
    for size in [
        PageSize::A4,
        PageSize::A5,
        PageSize::A3,
        PageSize::Letter,
        PageSize::Legal,
        PageSize::Tabloid,
    ] {
        let mut l = look.clone();
        l.page_size = size;
        let pdf = render_bill(&doc, &l).expect("render");
        assert_pdf(&pdf);
        let (w, h) = page_size_pt(&pdf, 1);
        let (ew, eh) = size.points();
        assert!((w - ew).abs() < 1.5, "{size:?} width {w} != {ew}");
        assert!((h - eh).abs() < 1.5, "{size:?} height {h} != {eh}");
    }
}

#[test]
fn bills_render_in_four_built_in_looks_and_custom_look() {
    let doc = bill();
    for preset in [
        LookPreset::Classic,
        LookPreset::Modern,
        LookPreset::Minimal,
        LookPreset::Warm,
    ] {
        let pdf = render_bill(&doc, &Look::new(preset)).expect("render");
        assert_pdf(&pdf);
    }
    let custom = Look {
        preset: LookPreset::Modern,
        accent: Some("#7a1f5c".into()),
        font: Some(FontChoice::Serif),
        page_size: PageSize::A5,
        margins_mm: Some(Margins::all(14.0)),
        ..Default::default()
    };
    let pdf = render_bill(&doc, &custom).expect("render custom");
    assert_pdf(&pdf);
    let (w, h) = page_size_pt(&pdf, 1);
    assert!((w - PageSize::A5.points().0).abs() < 1.5);
    assert!((h - PageSize::A5.points().1).abs() < 1.5);
}

#[test]
fn bill_prints_two_taxes_discount_part_payments_signature_and_all_stamps() {
    let mut doc = bill();
    doc.tax_total = Some("262.50".into());
    doc.taxes = vec![
        TaxLine {
            label: Some("VAT".into()),
            rate: Some("19".into()),
            amount: "234.18".into(),
            ..Default::default()
        },
        TaxLine {
            label: Some("City tax".into()),
            rate: Some("2".into()),
            amount: "28.32".into(),
            compound: true,
            ..Default::default()
        },
    ];
    doc.discount = Some(AmountLine {
        label: None,
        amount: "-50.00".into(),
    });
    doc.payments = vec![AmountLine {
        label: Some("Payment 12 Dec".into()),
        amount: "500.00".into(),
    }];
    doc.amount_paid = Some(AmountLine {
        label: None,
        amount: "500.00".into(),
    });
    doc.balance_due = Some(AmountLine {
        label: None,
        amount: "966.68".into(),
    });
    doc.signature = Some(Signature {
        label: "Authorised signature".into(),
        name: Some("A. Example".into()),
        date: Some("26 Dec 2026".into()),
        line_width_mm: 60.0,
    });
    doc.payment_details = Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L".into());

    let mut seen: Vec<Vec<u8>> = Vec::new();
    for status in [
        BillStatus::Draft,
        BillStatus::Paid,
        BillStatus::Overdue,
        BillStatus::WrittenOff,
    ] {
        doc.status = Some(status);
        let pdf = render_bill(&doc, &Look::new(LookPreset::Classic)).expect("render");
        assert_pdf(&pdf);
        assert!(!seen.contains(&pdf), "stamp {status:?} must change the PDF");
        seen.push(pdf);
    }
    // No stamp: must also render.
    doc.status = None;
    assert_pdf(&render_bill(&doc, &Look::new(LookPreset::Classic)).unwrap());
}

#[test]
fn bill_draws_png_jpg_and_svg_logos_and_extra_pictures() {
    for logo in [
        ImageData::png(tiny_png(120, 60, [180, 40, 40])),
        ImageData::jpg(tiny_jpg(120, 60, [40, 140, 60])),
        ImageData::svg(logo_svg()),
    ] {
        let mut doc = bill();
        doc.logo = Some(logo);
        doc.pictures.push(PlacedImage {
            name: "corner".into(),
            image: ImageData::svg(logo_svg()),
            x_mm: 5.0,
            y_mm: 5.0,
            width_mm: Some(12.0),
            height_mm: Some(12.0),
            opacity: 0.5,
            on_every_page: false,
        });
        let pdf = render_bill(&doc, &Look::new(LookPreset::Modern)).unwrap();
        assert_pdf(&pdf);
        assert_eq!(page_count(&pdf), 1);
    }
}

#[test]
fn extra_picture_draws_on_every_page_only_when_asked() {
    let base = bill();
    // Make the bill 2 pages with many lines.
    let mut doc = base.clone();
    doc.lines = (0..90)
        .map(|i| BillLine {
            description: format!("Line item {i} with some words to wrap"),
            quantity: Some("1".into()),
            unit_price: Some("10.00".into()),
            amount: "10.00".into(),
            kind: "manual".into(),
            ..Default::default()
        })
        .collect();
    doc.total = "900.00".into();
    let picture = ImageData::png(tiny_png(80, 80, [200, 30, 30]));
    doc.pictures.push(PlacedImage {
        name: "mark".into(),
        image: picture.clone(),
        x_mm: 8.0,
        y_mm: 8.0,
        width_mm: Some(10.0),
        height_mm: Some(10.0),
        opacity: 1.0,
        on_every_page: true,
    });
    let look = Look::new(LookPreset::Modern);
    let pages = preview_bill_png(&doc, &look, 1.0).expect("preview");
    assert!(pages.len() >= 2, "expected several pages");
    let check_red = |png: &[u8]| -> bool {
        let img = image::load_from_memory(png).unwrap().to_rgb8();
        let x = ((8.0 + 2.0) / 25.4 * 72.0) as u32;
        let y = ((8.0 + 5.0) / 25.4 * 72.0) as u32;
        let p = img.get_pixel(x, y);
        p[0] > 150 && p[1] < 100
    };
    assert!(check_red(&pages[0]), "picture missing on page 1");
    assert!(check_red(&pages[1]), "picture missing on page 2");
}

#[test]
fn payment_qr_epc_payload_matches_old_format() {
    let qr = PaymentQr::Epc {
        name: "Northwind Studio Ltd".into(),
        iban: "GB29 NWBK 6016 1331 9268 19".into(),
        bic: "NWBK GB2L".into(),
        amount: "1428.00".into(),
        remittance: "2026-0042".into(),
    };
    assert_eq!(
        qr.payload(),
        "BCD\n002\n1\nSCT\nNWBKGB2L\nNorthwind Studio Ltd\nGB29NWBK60161331926819\nEUR1428.00\n\n\n2026-0042"
    );
    let mut doc = bill();
    doc.payment_qr = Some(qr);
    doc.total = "1 428.00".into();
    assert_pdf(&render_bill(&doc, &Look::default()).unwrap());
    doc.payment_qr = Some(PaymentQr::Url {
        url: "https://pay.example/2026-0042".into(),
    });
    assert_pdf(&render_bill(&doc, &Look::default()).unwrap());
}

#[test]
fn bill_prints_rich_notes_terms_and_quote_and_credit_note() {
    let mut doc = bill();
    doc.notes = Some("Thank you.\n\n**Pay in 30 days.**\n- Bank transfer\n*Card* accepted".into());
    doc.terms = Some("Late payments carry 2% interest.".into());
    assert_pdf(&render_bill(&doc, &Look::default()).unwrap());

    let mut quote = bill();
    quote.kind = BillKind::Quote;
    quote.number = "Q-2026-7".into();
    quote.due_date = Some("31 January 2027".into());
    quote.status = Some(BillStatus::Draft);
    let pdf = render_bill(&quote, &Look::new(LookPreset::Minimal)).unwrap();
    assert_pdf(&pdf);

    let mut credit = bill();
    credit.kind = BillKind::CreditNote;
    credit.number = "CN-2026-1".into();
    credit.reference = Some("2026-0042".into());
    credit.reason = Some("Returned goods".into());
    credit.taxes = vec![TaxLine {
        label: Some("VAT".into()),
        rate: Some("19".into()),
        amount: "234.18".into(),
        taxable: Some("1 232.50".into()),
        ..Default::default()
    }];
    assert_pdf(&render_bill(&credit, &Look::new(LookPreset::Warm)).unwrap());
}

#[test]
fn bill_handles_rtl_scripts_and_long_words() {
    let seller_ar = Party {
        name: "شركة النور للتجارة".into(),
        address: "شارع الملك فهد ١٢\nالرياض".into(),
        ..Default::default()
    };
    let buyer_he = Party {
        name: "מאפיית הציפור הכחולה".into(),
        address: "רחוב השוק 8\nתל אביב".into(),
        ..Default::default()
    };
    let mut doc = BillDoc::invoice("2026-0100", seller_ar, buyer_he);
    doc.issue_date = "٢٦ ديسمبر ٢٠٢٦".into();
    doc.due_date = Some("٢٥ يناير ٢٠٢٧".into());
    doc.rtl = true;
    doc.currency = "EUR".into();
    doc.status = Some(BillStatus::Overdue);
    doc.lines = vec![
        BillLine {
            description: "تصميم موقع إلكتروني — صفحة رئيسية".into(),
            quantity: Some("١٢٫٥".into()),
            unit_price: Some("٩٥٫٠٠".into()),
            amount: "١١8٧٫٥٠".into(),
            kind: "time".into(),
            ..Default::default()
        },
        BillLine {
            description: "Averyveryveryveryveryveryveryveryveryveryveryveryveryverylongunbreakablewordwithoutanyspaces".into(),
            quantity: Some("1".into()),
            unit_price: Some("10.00".into()),
            amount: "10.00".into(),
            ..Default::default()
        },
        BillLine {
            description: "Ελληνικά και Кириллица — проверка".into(),
            quantity: Some("1".into()),
            unit_price: Some("5.00".into()),
            amount: "5.00".into(),
            ..Default::default()
        },
    ];
    doc.subtotal = Some("1 242.50".into());
    doc.taxes = vec![TaxLine {
        label: None,
        rate: Some("19".into()),
        amount: "236.08".into(),
        ..Default::default()
    }];
    doc.total = "1 478.58".into();
    doc.payment_details = Some("IBAN: SA03 8000 0000 6080 1016 7519\nBIC: RNCBSARI".into());
    doc.payment_qr = Some(PaymentQr::Url {
        url: "https://pay.example/2026-0100".into(),
    });
    doc.notes = Some("شكراً لتعاملكم معنا.\n\n**الشروط:** الدفع خلال ٣٠ يوماً.".into());
    doc.signature = Some(Signature {
        label: "التوقيع".into(),
        name: Some("أ. محمد".into()),
        date: Some("٢٦ ديسمبر ٢٠٢٦".into()),
        line_width_mm: 62.0,
    });
    let look = Look::new(LookPreset::Modern);
    let pdf = render_bill(&doc, &look).unwrap();
    assert_pdf(&pdf);
    let (w, h) = page_size_pt(&pdf, 1);
    assert!((w - PageSize::A4.points().0).abs() < 1.5 && (h - PageSize::A4.points().1).abs() < 1.5);
    let pages = preview_bill_png(&doc, &look, 1.0).unwrap();
    assert_eq!(pages.len(), page_count(&pdf));
}

#[test]
fn bill_is_multi_page_with_repeated_table_layout() {
    let mut doc = bill();
    doc.lines = (0..110)
        .map(|i| BillLine {
            description: format!("Consulting work, day {i} — analysis, calls and a summary of everything that happened on this long day"),
            quantity: Some("8.00".into()),
            unit_price: Some("95.00".into()),
            amount: "760.00".into(),
            kind: "time".into(),
            ..Default::default()
        })
        .collect();
    doc.total = "83 600.00".into();
    let pdf = render_bill(&doc, &Look::new(LookPreset::Minimal)).unwrap();
    assert_pdf(&pdf);
    let pages = page_count(&pdf);
    assert!(pages >= 3, "expected at least 3 pages, got {pages}");
    let previews = preview_bill_png(&doc, &Look::new(LookPreset::Minimal), 1.0).unwrap();
    assert_eq!(previews.len(), pages);
}

#[test]
fn user_text_never_becomes_typst_code() {
    let evil = "#panic(\"pwned\")\n#set page(width: 10pt, height: 10pt)\n#let x = (1 / 0)\n$sum_(i=1)^n i$\n] #[ #image(\"C:/Windows/win.ini\")";
    let mut doc = bill();
    doc.number = evil.into();
    doc.seller.name = evil.into();
    doc.buyer.name = evil.into();
    doc.lines[0].description = evil.into();
    doc.notes = Some(evil.into());
    doc.terms = Some(evil.into());
    doc.payment_details = Some(evil.into());
    doc.project = Some(ProjectInfo {
        name: evil.into(),
        description: Some(evil.into()),
        ..Default::default()
    });
    let look = Look::new(LookPreset::Modern);
    let pdf = render_bill(&doc, &look).expect("user text must not break the template");
    assert_pdf(&pdf);
    let (w, h) = page_size_pt(&pdf, 1);
    assert!(
        (w - PageSize::A4.points().0).abs() < 1.5,
        "page width was changed by user text"
    );
    assert!(
        (h - PageSize::A4.points().1).abs() < 1.5,
        "page height was changed by user text"
    );

    let design = Design {
        page: DesignPage {
            size: "A4".into(),
            margin: Margins::default(),
        },
        elements: vec![
            Element::Text(DesignText {
                x: 40.0,
                y: 40.0,
                width: 400.0,
                height: 0.0,
                text: evil.into(),
                style: DesignTextStyle {
                    size: 10.0,
                    font: "Helvetica".into(),
                    color: "#000000".into(),
                    align: "left".into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            Element::Text(DesignText {
                x: 40.0,
                y: 80.0,
                width: 400.0,
                height: 0.0,
                text: "{{ invoice.number }}".into(),
                style: DesignTextStyle {
                    size: 10.0,
                    font: "Helvetica".into(),
                    color: "#000000".into(),
                    align: "left".into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            Element::Image(DesignImage {
                source: "C:/Windows/win.ini".into(),
                x: 40.0,
                y: 120.0,
                width: 100.0,
                height: 50.0,
                ..Default::default()
            }),
        ],
        assets: Vec::new(),
    };
    let pdf = render_design(&design, &doc).expect("design user text must stay data");
    assert_pdf(&pdf);
    let (w, h) = page_size_pt(&pdf, 1);
    assert!((w - PageSize::A4.points().0).abs() < 1.5 && (h - PageSize::A4.points().1).abs() < 1.5);
}

// ---------------------------------------------------------------------------
// Design
// ---------------------------------------------------------------------------

fn default_design_json() -> serde_json::Value {
    serde_json::json!({
        "page": {"size": "A4", "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
        "elements": [
            {"type": "text", "x": 56.7, "y": 66.7, "text": "INVOICE", "width": 300, "style": {"font": "Helvetica-Bold", "size": 28, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 56.7, "y": 106.7, "text": "{{ settings.company_name if settings.company_name else 'Your Company Name' }}", "width": 300, "style": {"font": "Helvetica-Bold", "size": 12, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 56.7, "y": 126.7, "text": "{{ settings.company_address if settings.company_address else '' }}", "width": 300, "style": {"font": "Helvetica", "size": 10, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 338.6, "y": 86.7, "text": "Invoice #:", "width": 80, "style": {"font": "Helvetica-Bold", "size": 9, "color": "#000000", "align": "right"}},
            {"type": "text", "x": 428.6, "y": 86.7, "text": "{{ invoice.display_number }}", "width": 110, "style": {"font": "Helvetica", "size": 9, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 338.6, "y": 106.7, "text": "Date:", "width": 80, "style": {"font": "Helvetica-Bold", "size": 9, "color": "#000000", "align": "right"}},
            {"type": "text", "x": 428.6, "y": 106.7, "text": "{{ format_date(invoice.issue_date) if invoice.issue_date else 'N/A' }}", "width": 110, "style": {"font": "Helvetica", "size": 9, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 56.7, "y": 156.7, "text": "Bill To:", "width": 300, "style": {"font": "Helvetica-Bold", "size": 10, "color": "#000000", "align": "left"}},
            {"type": "text", "x": 56.7, "y": 176.7, "text": "{{ invoice.client_name if invoice.client_name else 'Client Name' }}", "width": 300, "style": {"font": "Helvetica", "size": 10, "color": "#000000", "align": "left"}},
            {"type": "image", "x": 400, "y": 60, "width": 120, "height": 50, "source": "{{ get_logo_base64(settings.get_logo_path()) if settings.has_logo() and settings.get_logo_path() else '' }}"},
            {"type": "rectangle", "x": 56.7, "y": 210, "width": 480, "height": 18, "style": {"fill": "#eef3fa", "stroke": "#1b4d89", "strokeWidth": 0.8}},
            {"type": "line", "x": 56.7, "y": 240, "width": 480, "style": {"stroke": "#333333", "strokeWidth": 1}},
            {"type": "circle", "x": 460, "y": 280, "width": 50, "height": 50, "style": {"fill": "#f4e9dc", "stroke": "#a84a24", "strokeWidth": 1.5}},
            {"type": "table", "x": 56.7, "y": 250, "width": 480,
             "columns": [
                {"header": "Description", "width": 250, "field": "description", "align": "left"},
                {"header": "Qty", "width": 70, "field": "quantity", "align": "center"},
                {"header": "Unit Price", "width": 110, "field": "unit_price", "align": "right"},
                {"header": "Total", "width": 110, "field": "total_amount", "align": "right"}
             ],
             "data": "{{ invoice.all_line_items }}",
             "row_template": {
                "description": "{{ item.description }}",
                "quantity": "{{ item.quantity }}",
                "unit_price": "{{ format_money(item.unit_price) }}",
                "total_amount": "{{ format_money(item.total_amount) }}"
             },
             "style": {"headerBackground": "#f8f9fa", "headerTextColor": "#000000", "rowBackground": "#ffffff", "rowTextColor": "#000000", "altRowBackground": "#f8fafc", "borderWidth": 0.5}
            },
            {"type": "text", "x": 338.6, "y": 380, "width": 100, "text": "Total:", "style": {"font": "Helvetica-Bold", "size": 11, "color": "#000000", "align": "right"}},
            {"type": "text", "x": 448.6, "y": 380, "width": 90, "text": "{{ format_money(invoice.total_amount) }}", "style": {"font": "Helvetica-Bold", "size": 11, "color": "#000000", "align": "right"}},
            {"type": "qr_code", "x": 56.7, "y": 400, "width": 70, "height": 70, "epc": true},
            {"type": "barcode", "x": 150, "y": 410, "width": 180, "height": 45, "value": "{{ invoice.display_number }}"},
            {"type": "text", "x": 56.7, "y": 500, "width": 480, "text": "{{ invoice.notes if invoice.notes else 'Thank you for your business!' }}", "style": {"font": "Helvetica", "size": 9, "color": "#666666", "align": "left"}},
            {"type": "spacer", "height": 20},
            {"type": "made_up_kind", "x": 1, "y": 1}
        ]
    })
}

#[test]
fn design_renders_every_element_kind_and_property() {
    let mut doc = bill();
    doc.logo = Some(ImageData::png(tiny_png(120, 60, [30, 80, 140])));
    doc.notes = Some("Hello **bold**".into());
    doc.payment_qr = Some(PaymentQr::Epc {
        name: "Northwind Studio Ltd".into(),
        iban: "GB29NWBK60161331926819".into(),
        bic: "NWBKGB2L".into(),
        amount: "1466.68".into(),
        remittance: "2026-0042".into(),
    });
    let design = Design::from_json(&default_design_json().to_string()).expect("old JSON parses");
    assert_eq!(
        design.elements.len(),
        20,
        "unknown element kinds are skipped"
    );
    assert!(matches!(design.elements[0], Element::Text(_)));
    // Numeric strings accepted by the old schema.
    let lenient = r#"{"page":{"size":"Letter","margin":{"top":"15"}},"elements":[{"type":"text","x":"10","y":"12","width":"100","text":"Hi","style":{"size":"11"}}]}"#;
    let d2 = Design::from_json(lenient).unwrap();
    assert_eq!(d2.page.size, "Letter");
    assert_eq!(d2.page.margin.top, 15.0);
    match &d2.elements[0] {
        Element::Text(t) => assert_eq!(t.style.size, 11.0),
        _ => panic!("expected text"),
    }

    let pdf = render_design(&design, &doc).expect("design renders");
    assert_pdf(&pdf);
    assert_eq!(page_count(&pdf), 1);
    let pngs = preview_design_png(&design, &doc, 1.0).unwrap();
    assert_eq!(pngs.len(), 1);
}

#[test]
fn design_long_table_flows_and_moves_elements_below() {
    let mut doc = bill();
    doc.payment_qr = Some(PaymentQr::Url {
        url: "https://pay.example/x".into(),
    });
    doc.lines = (0..50)
        .map(|i| BillLine {
            description: format!(
                "Design item {i} with a verylongunbreakabletokenthatshouldstillwrap{}",
                i
            ),
            quantity: Some("4.00".into()),
            unit_price: Some("95.00".into()),
            amount: "380.00".into(),
            kind: "time".into(),
            ..Default::default()
        })
        .collect();
    let json = default_design_json();
    let design = Design::from_value(&json);
    let pdf = render_design(&design, &doc).expect("long design");
    assert_pdf(&pdf);
    let pages = page_count(&pdf);
    assert!(pages >= 2, "table must flow across pages, got {pages}");
    // Elements below the table stay on the last page.
    let previews = preview_design_png(&design, &doc, 1.0).unwrap();
    assert_eq!(previews.len(), pages);
}

#[test]
fn design_expression_subset_and_missing_fields() {
    let mut doc = bill();
    doc.kind = BillKind::Quote;
    doc.notes = Some("Note".into());
    doc.terms = Some("Terms".into());
    doc.discount = Some(AmountLine {
        label: None,
        amount: "50.00".into(),
    });
    let json = serde_json::json!({
        "page": {"size": "A4"},
        "elements": [
            {"type": "text", "x": 10, "y": 10, "width": 400, "text": "{{ 'Discount:' if quote.discount_value else 'Subtotal:' }}", "style": {"size": 10}},
            {"type": "text", "x": 10, "y": 30, "width": 400, "text": "{{ '-' ~ format_money(quote.discount_value) }}", "style": {"size": 10}},
            {"type": "text", "x": 10, "y": 50, "width": 400, "text": "{{ [quote.notes, quote.terms] | select | join(' / ') }}", "style": {"size": 10}},
            {"type": "text", "x": 10, "y": 70, "width": 400, "text": "{{ quote.not_a_field }}", "style": {"size": 10}},
            {"type": "text", "x": 10, "y": 90, "width": 400, "text": "{{ this is not valid }}", "style": {"size": 10}},
            {"type": "text", "x": 10, "y": 110, "width": 400, "text": "{{ invoice.subtotal if invoice.subtotal is not none else '0.00' }}", "style": {"size": 10}}
        ]
    });
    let design = Design::from_value(&json);
    let pdf = render_design(&design, &doc).expect("expressions render");
    assert_pdf(&pdf);
    // Check the prepared data the template gets: values are resolved in Rust.
    let ctx = twb_pdf::test_support::design_data_for_test(&design, &doc).unwrap();
    let texts: Vec<&str> = ctx["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["lines"][0].as_str().unwrap())
        .collect();
    assert_eq!(texts[0], "Discount:");
    assert_eq!(texts[1], "-50.00");
    assert_eq!(texts[2], "Note / Terms");
    assert_eq!(texts[3], "");
    assert_eq!(texts[4], "{{ this is not valid }}");
    assert_eq!(texts[5], "1 232.50");
}

#[test]
fn design_empty_table_prints_no_data_and_bad_image_sources_are_skipped() {
    let json = serde_json::json!({
        "page": {"size": "A4"},
        "elements": [
            {"type": "table", "x": 40, "y": 40, "width": 400,
             "columns": [{"header": "A", "field": "a", "width": 200}, {"header": "B", "field": "b", "width": 200}],
             "data": "{{ invoice.expenses }}",
             "row_template": {"a": "{{ item.a }}", "b": "{{ item.b }}"}
            },
            {"type": "image", "x": 40, "y": 200, "width": 50, "height": 50, "source": "../../../etc/passwd"},
            {"type": "image", "x": 100, "y": 200, "width": 50, "height": 50, "source": "data:image/png;base64,AAAA"},
            {"type": "image", "x": 160, "y": 200, "width": 50, "height": 50, "source": "missing.png"}
        ]
    });
    let design = Design::from_value(&json);
    let doc = bill();
    let pdf = render_design(&design, &doc).expect("render with missing pictures");
    assert_pdf(&pdf);
    let data = twb_pdf::test_support::design_data_for_test(&design, &doc).unwrap();
    let table = &data["elements"][0];
    assert_eq!(table["rows"][0][0][0], "No data");
    assert_eq!(
        data["elements"].as_array().unwrap().len(),
        1,
        "missing pictures are skipped"
    );
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

fn report() -> ReportDoc {
    let mut rep = ReportDoc::new("Time Entries Report");
    rep.landscape = true;
    rep.meta_left = vec!["Period: 01/12/2026 to 26/12/2026".into()];
    rep.meta_right = vec!["Generated: 26/12/2026 14:30".into()];
    rep.filters = vec![
        FilterItem::Pair {
            label: "User".into(),
            value: "alice".into(),
        },
        FilterItem::Pair {
            label: "Project".into(),
            value: "Website".into(),
        },
    ];
    let mut t = ReportTable::simple(&["User", "Client", "Duration", "Notes"], Vec::new());
    t.columns[2].align = Align::Center;
    t.rows.push(ReportRow {
        cells: vec!["Monday, 01.12.2026".into()],
        kind: ReportRowKind::Group,
    });
    for i in 0..6 {
        t.rows.push(ReportRow {
            cells: vec![
                "alice".into(),
                "Bluebird Bakery".into(),
                "02:30".into(),
                format!(
                    "Notes for entry {i} with a verylongunbreakabletokenthatshouldwrap{}",
                    i
                ),
            ],
            kind: ReportRowKind::Normal,
        });
    }
    t.rows.push(ReportRow {
        cells: vec!["subtotal".into(), "".into(), "15:00".into(), "".into()],
        kind: ReportRowKind::Total,
    });
    t.totals = vec![
        "Total: 6 entries".into(),
        "".into(),
        "15:00".into(),
        "✓".into(),
    ];
    rep.sections.push(ReportSection::Table(t));
    rep.sections.push(ReportSection::BarChart(ReportChart {
        title: Some("Top Projects".into()),
        bars: vec![
            ReportBar {
                label: "Website".into(),
                value_text: "42.50 h".into(),
                value: 42.5,
            },
            ReportBar {
                label: "Brand".into(),
                value_text: "18.00 h".into(),
                value: 18.0,
            },
        ],
        ..Default::default()
    }));
    rep
}

#[test]
fn report_renders_title_filters_table_totals_chart_form_and_signature() {
    let rep = report();
    let pdf = render_report(&rep).expect("report");
    assert_pdf(&pdf);
    let (w, h) = page_size_pt(&pdf, 1);
    assert!(w > h, "landscape report should be wider than tall");
    let pngs = preview_report_png(&rep, 1.0).unwrap();
    assert_eq!(pngs.len(), page_count(&pdf));

    let mut form = ReportDoc::new("Time-Off Request Form");
    form.heading = Some("Northwind Studio Ltd".into());
    form.sections
        .push(ReportSection::KeyValues(ReportKeyValues {
            title: None,
            rows: vec![
                ("Employee".into(), "Alice Example".into()),
                ("Status".into(), "Pending".into()),
            ],
            note: Some("Saved copy".into()),
        }));
    form.sections.push(ReportSection::Text(ReportText {
        title: Some("Approval".into()),
        text: "Pending approval.\n\n**No approver yet.**".into(),
    }));
    form.sections
        .push(ReportSection::Signature(ReportSignature {
            title: Some("Signatures".into()),
            columns: vec![
                SignatureColumn {
                    title: "Employee signature".into(),
                    lines: vec!["Name: Alice".into()],
                },
                SignatureColumn {
                    title: "Approver signature".into(),
                    lines: vec!["Name: ____".into()],
                },
            ],
        }));
    let form_pdf = render_report(&form).expect("form");
    assert_pdf(&form_pdf);
    assert_eq!(page_count(&form_pdf), 1);
}

#[test]
fn report_paginates_long_tables_and_handles_empty_sections_and_rtl() {
    let mut rep = ReportDoc::new("Mileage Report");
    rep.footer_text = Some("Generated with Time Will Bill".into());
    let mut t = ReportTable::simple(&["Date", "User", "Route", "Amount"], Vec::new());
    for i in 0..90 {
        t.rows.push(ReportRow {
            cells: vec![
                format!("2026-12-{:02}", i % 28 + 1),
                "alice".into(),
                format!("Trip {i} with some notes"),
                "12.50".into(),
            ],
            kind: ReportRowKind::Normal,
        });
    }
    t.totals = vec!["".into(), "".into(), "Total".into(), "1 125.00".into()];
    rep.sections.push(ReportSection::Table(t));
    rep.sections.push(ReportSection::BarChart(ReportChart {
        title: None,
        bars: Vec::new(),
        empty_text: Some("No data".into()),
        ..Default::default()
    }));
    let pdf = render_report(&rep).expect("long report");
    assert_pdf(&pdf);
    assert!(page_count(&pdf) >= 3);

    rep.rtl = true;
    rep.landscape = false;
    assert_pdf(&render_report(&rep).expect("rtl report"));
}

// ---------------------------------------------------------------------------
// Append receipts and embed XML
// ---------------------------------------------------------------------------

#[test]
fn append_receipts_joins_pdfs_and_pictures_behind_a_bill() {
    let base = render_bill(&bill(), &Look::default()).unwrap();
    assert_eq!(page_count(&base), 1);
    let receipt_pdf = render_report(&ReportDoc::new("Receipt")).unwrap();
    let picture = ImageData::png(tiny_png(400, 200, [20, 90, 160]));

    let joined =
        append_receipts(&base, &[Receipt::Pdf(receipt_pdf), Receipt::Image(picture)]).unwrap();
    assert_pdf(&joined);
    assert_eq!(page_count(&joined), 3);
    let (w, h) = page_size_pt(&joined, 3);
    assert!((w - 192.0).abs() < 1.0, "image page width {w}");
    assert!((h - 96.0).abs() < 1.0, "image page height {h}");

    // Empty list returns the base unchanged.
    assert_eq!(append_receipts(&base, &[]).unwrap(), base);
    // Broken PDF is refused, not silently dropped.
    assert!(append_receipts(&base, &[Receipt::Pdf(b"not a pdf".to_vec())]).is_err());
    assert!(append_receipts(b"not a pdf", &[Receipt::Pdf(base.clone())]).is_err());
}

#[test]
fn embed_xml_attaches_factur_x_and_pdfa3_metadata() {
    let mut doc = bill();
    doc.payment_qr = None;
    let look = Look::new(LookPreset::Modern);
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?><rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"><rsm:ExchangedDocument/></rsm:CrossIndustryInvoice>"#;

    // 1. Normal PDF -> embed_xml adds PDF/A-3 identification, output intent and attachment.
    let normal = render_bill(&doc, &look).unwrap();
    let out = embed_xml(&normal, xml, &XmlEmbed::default()).unwrap();
    assert_pdf(&out);
    assert_eq!(page_count(&out), page_count(&normal));
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("factur-x.xml"), "file name missing");
    assert!(text.contains("EmbeddedFiles"), "name tree missing");
    assert!(text.contains("pdfaid:part"), "PDF/A id missing");
    assert!(text.contains("fx:DocumentType"), "Factur-X XMP missing");
    assert!(text.contains("GTS_PDFA1"), "output intent missing");
    assert!(text.contains("AFRelationship"), "AF relationship missing");

    // 2. Typst PDF/A-3b -> attachment only addition.
    let mut a3look = look.clone();
    a3look.pdfa3 = true;
    let a3 = render_bill(&doc, &a3look).unwrap();
    let out_a3 = embed_xml(&a3, xml, &XmlEmbed::default()).unwrap();
    assert_eq!(page_count(&out_a3), page_count(&a3));
    let text_a3 = String::from_utf8_lossy(&out_a3);
    assert!(text_a3.contains("factur-x.xml"));
    assert!(text_a3.contains("fx:ConformanceLevel"));

    // 3. Custom file name, mime type and relationship.
    let custom = XmlEmbed {
        file_name: "zugferd-invoice.xml".into(),
        mime_type: "application/xml".into(),
        relationship: XmlRelationship::Data,
        description: None,
        pdfa3: false,
        facturx: false,
        conformance_level: "BASIC".into(),
    };
    let out_custom = embed_xml(&normal, xml, &custom).unwrap();
    let text_custom = String::from_utf8_lossy(&out_custom);
    assert!(text_custom.contains("zugferd-invoice.xml"));
    assert!(text_custom.contains("/Data"));
    assert!(!text_custom.contains("fx:DocumentType"));

    assert!(embed_xml(b"not a pdf", xml, &XmlEmbed::default()).is_err());
}

#[test]
fn fonts_cover_latin_greek_cyrillic_arabic_and_hebrew() {
    let mut doc = bill();
    doc.lines = vec![
        BillLine {
            description: "Latin: The quick brown fox; Ελληνικά; Кириллица".into(),
            quantity: Some("1".into()),
            unit_price: Some("1.00".into()),
            amount: "1.00".into(),
            ..Default::default()
        },
        BillLine {
            description: "العربية: تصميم موقع إلكتروني".into(),
            quantity: Some("1".into()),
            unit_price: Some("1.00".into()),
            amount: "1.00".into(),
            ..Default::default()
        },
        BillLine {
            description: "עברית: מאפיית הציפור הכחולה".into(),
            quantity: Some("1".into()),
            unit_price: Some("1.00".into()),
            amount: "1.00".into(),
            ..Default::default()
        },
    ];
    let pdf = render_bill(&doc, &Look::new(LookPreset::Classic)).unwrap();
    assert_pdf(&pdf);
}

#[test]
fn a_qr_code_with_data_field_epc_is_an_epc_code() {
    let design = Design::from_json(
        r#"{"page":{"size":"A4"},"elements":[
            {"type":"qr_code","x":10,"y":10,"width":50,"height":50,"dataField":"epc"},
            {"type":"qr_code","x":10,"y":80,"width":50,"height":50,"dataField":"girocode"},
            {"type":"qr_code","x":10,"y":150,"width":50,"height":50,"dataField":"{{ invoice.number }}"}
        ]}"#,
    )
    .expect("design");
    let codes: Vec<&crate::model::DesignCode> = design
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::QrCode(c) => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(codes.len(), 3);
    assert!(codes[0].is_epc());
    assert!(codes[1].is_epc());
    assert!(!codes[2].is_epc());
}
