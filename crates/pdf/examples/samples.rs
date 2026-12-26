//! Write sample PDFs (and PNG page pictures) for every part of the crate.
//!
//! Run: `cargo run --example samples -- <folder>`

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use twb_pdf::*;

fn logo_svg(color: &str, accent: &str) -> ImageData {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="220" height="72" viewBox="0 0 220 72">
  <rect x="4" y="4" width="64" height="64" rx="14" fill="{color}"/>
  <path d="M20 22 h34 M20 36 h34 M20 50 h20" stroke="#ffffff" stroke-width="7" stroke-linecap="round"/>
  <circle cx="58" cy="52" r="7" fill="{accent}"/>
</svg>"##
    );
    ImageData::svg(svg.into_bytes())
}

fn png_logo() -> ImageData {
    let img = image::RgbImage::from_fn(200, 80, |x, y| {
        if x < 76 && (6..74).contains(&y) {
            image::Rgb([168, 74, 36])
        } else if (24..56).contains(&y) && (92..188).contains(&x) {
            image::Rgb([43, 33, 24])
        } else {
            image::Rgb([255, 255, 255])
        }
    });
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    ImageData::png(out.into_inner())
}

fn decorative_png() -> ImageData {
    let img = image::RgbImage::from_fn(300, 300, |x, y| {
        let dx = x as f32 - 150.0;
        let dy = y as f32 - 150.0;
        let r = (dx * dx + dy * dy).sqrt();
        if r > 120.0 && r < 140.0 {
            image::Rgb([27, 77, 137])
        } else if r > 80.0 && r < 96.0 {
            image::Rgb([200, 120, 60])
        } else {
            image::Rgb([250, 248, 243])
        }
    });
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    ImageData::png(out.into_inner())
}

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

fn lines(short: bool) -> Vec<BillLine> {
    let mut v = vec![
        BillLine {
            description: "Design work — landing page and brand refresh".into(),
            quantity: Some("12.50".into()),
            unit_price: Some("95.00".into()),
            amount: "1 187.50".into(),
            kind: "time".into(),
            note: Some("Includes accessibility review".into()),
            ..Default::default()
        },
        BillLine {
            description: "Hosting and daily backups".into(),
            quantity: Some("1".into()),
            unit_price: Some("45.00".into()),
            amount: "45.00".into(),
            kind: "manual".into(),
            ..Default::default()
        },
    ];
    if !short {
        v.push(BillLine {
            description: "Printed welcome cards (500 pieces)".into(),
            quantity: Some("500".into()),
            unit_price: Some("0.32".into()),
            amount: "160.00".into(),
            kind: "goods".into(),
            ..Default::default()
        });
    }
    v
}

fn base_invoice(short: bool) -> BillDoc {
    let mut doc = BillDoc::invoice("2026-0042", seller(), buyer());
    doc.issue_date = "26 December 2026".into();
    doc.due_date = Some("25 January 2027".into());
    doc.currency = "EUR".into();
    doc.lines = lines(short);
    doc.subtotal = Some(if short { "1 232.50" } else { "1 392.50" }.into());
    doc.taxes = vec![TaxLine {
        label: None,
        rate: Some("19".into()),
        amount: if short { "234.18" } else { "264.58" }.into(),
        ..Default::default()
    }];
    doc.total = if short { "1 466.68" } else { "1 657.08" }.into();
    doc.payment_details =
        Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L\nReference: 2026-0042".into());
    doc.payment_qr = Some(PaymentQr::Epc {
        name: "Northwind Studio Ltd".into(),
        iban: "GB29NWBK60161331926819".into(),
        bic: "NWBKGB2L".into(),
        amount: if short { "1466.68" } else { "1657.08" }.into(),
        remittance: "2026-0042".into(),
    });
    doc.notes = Some("Thank you for your business.".into());
    doc.terms =
        Some("Payment due within 30 days. Late payments carry 2% interest per month.".into());
    doc.logo = Some(logo_svg("#1B4D89", "#E0A030"));
    doc
}

struct Out {
    dir: PathBuf,
}

impl Out {
    fn save(&self, name: &str, pdf: &[u8], pngs: &[Vec<u8>]) {
        let path = self.dir.join(format!("{name}.pdf"));
        fs::write(&path, pdf).expect("write pdf");
        let png_dir = self.dir.join("png");
        fs::create_dir_all(&png_dir).expect("create png folder");
        for (i, png) in pngs.iter().enumerate() {
            fs::write(png_dir.join(format!("{name}-{}.png", i + 1)), png).expect("write png");
        }
        let pages = lopdf::Document::load_mem(pdf)
            .map(|d| d.get_pages().len())
            .unwrap_or(0);
        println!(
            "{name}.pdf ({} bytes, {} PDF page(s), {} preview(s))",
            pdf.len(),
            pages,
            pngs.len()
        );
    }
}

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: cargo run --example samples -- <folder>");
        std::process::exit(2);
    });
    let dir = PathBuf::from(folder);
    fs::create_dir_all(&dir).expect("create folder");
    let out = Out { dir: dir.clone() };

    // 1. Four built-in looks (one page each).
    let doc = base_invoice(true);
    for preset in [
        LookPreset::Classic,
        LookPreset::Modern,
        LookPreset::Minimal,
        LookPreset::Warm,
    ] {
        let look = Look::new(preset);
        let pdf = render_bill(&doc, &look).expect("bill");
        let pngs = preview_bill_png(&doc, &look, 2.0).expect("png");
        out.save(
            match preset {
                LookPreset::Classic => "bill-classic",
                LookPreset::Modern => "bill-modern",
                LookPreset::Minimal => "bill-minimal",
                LookPreset::Warm => "bill-warm",
            },
            &pdf,
            &pngs,
        );
    }

    // 2. Custom look (own colours, serif type, A5, own margins).
    let custom = Look {
        preset: LookPreset::Modern,
        accent: Some("#7A1F5C".into()),
        font: Some(FontChoice::Serif),
        page_size: PageSize::A5,
        margins_mm: Some(Margins {
            top: 14.0,
            right: 13.0,
            bottom: 16.0,
            left: 13.0,
        }),
        ..Default::default()
    };
    let pdf = render_bill(&doc, &custom).expect("custom look");
    let pngs = preview_bill_png(&doc, &custom, 2.0).expect("png");
    out.save("bill-custom-look-a5", &pdf, &pngs);

    // 3. Full detail: two taxes, discount, part payments, paid stamp, signature, PNG logo, picture.
    let mut detail = base_invoice(false);
    detail.status = Some(BillStatus::Paid);
    detail.logo = Some(png_logo());
    detail.subtotal = Some("1 342.50".into());
    detail.discount = Some(AmountLine {
        label: Some("Welcome discount".into()),
        amount: "-50.00".into(),
    });
    detail.tax_total = Some("245.78".into());
    detail.taxes = vec![
        TaxLine {
            label: Some("VAT".into()),
            rate: Some("19".into()),
            amount: "245.78".into(),
            ..Default::default()
        },
        TaxLine {
            label: Some("City tax".into()),
            rate: Some("2".into()),
            amount: "25.85".into(),
            compound: true,
            ..Default::default()
        },
    ];
    detail.total = "1 564.13".into();
    detail.payment_qr = Some(PaymentQr::Epc {
        name: "Northwind Studio Ltd".into(),
        iban: "GB29NWBK60161331926819".into(),
        bic: "NWBKGB2L".into(),
        amount: "1564.13".into(),
        remittance: "2026-0042".into(),
    });
    detail.payments = vec![AmountLine {
        label: Some("Payment 12 Dec 2026".into()),
        amount: "1 000.00".into(),
    }];
    detail.amount_paid = Some(AmountLine {
        label: None,
        amount: "1 000.00".into(),
    });
    detail.balance_due = Some(AmountLine {
        label: None,
        amount: "564.13".into(),
    });
    detail.payment_details = Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L\nReference: 2026-0042\n**Paid** by bank transfer on 12 Dec".into());
    detail.notes = Some("Thank you for your business.\n\n**Payment terms:** 30 days.\n- Bank transfer preferred\n- Card payments on request\n\nQuestions? Call *+44 117 555 0100*.".into());
    detail.terms = Some(
        "Title to goods passes on full payment. Late payments carry 2% interest per month.".into(),
    );
    detail.signature = Some(Signature {
        label: "Authorised signature".into(),
        name: Some("A. Example".into()),
        date: Some("26 Dec 2026".into()),
        line_width_mm: 62.0,
    });
    detail.pictures.push(PlacedImage {
        name: "seal".into(),
        image: decorative_png(),
        x_mm: 20.0,
        y_mm: 235.0,
        width_mm: Some(34.0),
        height_mm: Some(34.0),
        opacity: 1.0,
        on_every_page: false,
    });
    let look = Look::new(LookPreset::Warm);
    let pdf = render_bill(&detail, &look).expect("detail bill");
    let pngs = preview_bill_png(&detail, &look, 2.0).expect("png");
    out.save("bill-detail-paid-two-taxes", &pdf, &pngs);

    // 4. Stamps: draft, overdue, written off (Minimal look).
    for (status, name) in [
        (BillStatus::Draft, "bill-stamp-draft"),
        (BillStatus::Overdue, "bill-stamp-overdue"),
        (BillStatus::WrittenOff, "bill-stamp-written-off"),
    ] {
        let mut d = base_invoice(true);
        d.status = Some(status);
        let look = Look::new(LookPreset::Minimal);
        let pdf = render_bill(&d, &look).expect("stamp bill");
        let pngs = preview_bill_png(&d, &look, 2.0).expect("png");
        out.save(name, &pdf, &pngs);
    }

    // 5. Quote and credit note.
    let mut quote = base_invoice(true);
    quote.kind = BillKind::Quote;
    quote.number = "Q-2026-0107".into();
    quote.due_date = Some("31 January 2027".into());
    quote.status = None;
    quote.payment_qr = None;
    quote.payment_details = None;
    quote.total_label = Some("Total".into());
    quote.notes = Some("Work starts after your written approval.\n\n**Includes:** design, build and two review rounds.".into());
    let look = Look::new(LookPreset::Classic);
    let pdf = render_bill(&quote, &look).expect("quote");
    let pngs = preview_bill_png(&quote, &look, 2.0).expect("png");
    out.save("quote-classic", &pdf, &pngs);

    let mut credit = base_invoice(true);
    credit.kind = BillKind::CreditNote;
    credit.number = "CN-2026-0004".into();
    credit.issue_date = "28 December 2026".into();
    credit.due_date = None;
    credit.reference = Some("2026-0042".into());
    credit.reason = Some("Returned printed welcome cards (not delivered).".into());
    credit.lines = vec![BillLine {
        description: "Printed welcome cards (500 pieces) — returned".into(),
        quantity: Some("500".into()),
        unit_price: Some("0.32".into()),
        amount: "160.00".into(),
        kind: "goods".into(),
        ..Default::default()
    }];
    credit.subtotal = Some("160.00".into());
    credit.taxes = vec![TaxLine {
        label: Some("VAT".into()),
        rate: Some("19".into()),
        amount: "30.40".into(),
        taxable: Some("160.00".into()),
        ..Default::default()
    }];
    credit.total = "190.40".into();
    credit.payment_qr = None;
    credit.payment_details = None;
    credit.status = None;
    let look = Look::new(LookPreset::Minimal);
    let pdf = render_bill(&credit, &look).expect("credit note");
    let pngs = preview_bill_png(&credit, &look, 2.0).expect("png");
    out.save("credit-note-minimal", &pdf, &pngs);

    // 6. Right-to-left (Arabic + Hebrew) with a long word and Greek/Cyrillic.
    let seller_ar = Party {
        name: "شركة النور للتجارة".into(),
        address: "شارع الملك فهد ١٢\nالرياض".into(),
        email: Some("billing@noor.example".into()),
        ..Default::default()
    };
    let buyer_he = Party {
        name: "מאפיית הציפור הכחולה".into(),
        address: "רחוב השוק 8\nתל אביב".into(),
        ..Default::default()
    };
    let mut rtl = BillDoc::invoice("2026-0100", seller_ar, buyer_he);
    rtl.issue_date = "٢٦ ديسمبر ٢٠٢٦".into();
    rtl.due_date = Some("٢٥ يناير ٢٠٢٧".into());
    rtl.currency = "EUR".into();
    rtl.rtl = true;
    rtl.status = Some(BillStatus::Overdue);
    rtl.lines = vec![
        BillLine {
            description: "تصميم موقع إلكتروني — صفحة رئيسية".into(),
            quantity: Some("١٢٫٥".into()),
            unit_price: Some("٩٥٫٠٠".into()),
            amount: "١١8٧٫٥٠".into(),
            kind: "time".into(),
            ..Default::default()
        },
        BillLine {
            description: "استضافة ونسخ احتياطي".into(),
            quantity: Some("1".into()),
            unit_price: Some("45.00".into()),
            amount: "45.00".into(),
            kind: "manual".into(),
            ..Default::default()
        },
        BillLine {
            description: "Averyveryveryveryveryveryveryveryveryveryveryveryverylongunbreakablewordwithoutspaces and Ελληνικά / Кириллица".into(),
            quantity: Some("1".into()),
            unit_price: Some("10.00".into()),
            amount: "10.00".into(),
            ..Default::default()
        },
    ];
    rtl.subtotal = Some("1 242.50".into());
    rtl.taxes = vec![TaxLine {
        label: None,
        rate: Some("19".into()),
        amount: "236.08".into(),
        ..Default::default()
    }];
    rtl.total = "1 478.58".into();
    rtl.payment_details = Some("IBAN: SA03 8000 0000 6080 1016 7519\nBIC: RNCBSARI".into());
    rtl.payment_qr = Some(PaymentQr::Url {
        url: "https://pay.example/2026-0100".into(),
    });
    rtl.notes = Some("شكراً لتعاملكم معنا.\n\n**الشروط:** الدفع خلال ٣٠ يوماً.".into());
    rtl.signature = Some(Signature {
        label: "التوقيع".into(),
        name: Some("أ. محمد".into()),
        date: Some("٢٦ ديسمبر ٢٠٢٦".into()),
        line_width_mm: 62.0,
    });
    let look = Look::new(LookPreset::Modern);
    let pdf = render_bill(&rtl, &look).expect("rtl bill");
    let pngs = preview_bill_png(&rtl, &look, 2.0).expect("png");
    out.save("bill-rtl-arabic-hebrew", &pdf, &pngs);

    // 7. Long bill: many lines, repeated table head, page x of y.
    let mut long = base_invoice(false);
    long.lines = (0..65)
        .map(|i| BillLine {
            description: format!(
                "Consulting day {} — workshops, calls, review notes and follow-up actions with a verylongunbreakabletokenthatmustwrap{}",
                i + 1, i
            ),
            quantity: Some("7.50".into()),
            unit_price: Some("95.00".into()),
            amount: "712.50".into(),
            kind: "time".into(),
            ..Default::default()
        })
        .collect();
    long.subtotal = Some("46 312.50".into());
    long.taxes = vec![TaxLine {
        label: None,
        rate: Some("19".into()),
        amount: "8 799.38".into(),
        ..Default::default()
    }];
    long.total = "55 111.88".into();
    let look = Look::new(LookPreset::Modern);
    let pdf = render_bill(&long, &look).expect("long bill");
    let pngs = preview_bill_png(&long, &look, 2.0).expect("png");
    out.save("bill-long-multipage", &pdf, &pngs);

    // 8. Free-placement design from the old default template JSON.
    let design_json = r##"{
      "page": {"size": "A4", "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
      "elements": [
        {"type": "rectangle", "x": 57, "y": 54, "width": 481, "height": 3, "style": {"fill": "#1B4D89", "stroke": null, "strokeWidth": 0}},
        {"type": "text", "x": 57, "y": 68, "width": 280, "height": 34, "text": "INVOICE", "style": {"font": "Helvetica-Bold", "size": 28, "color": "#111827", "align": "left"}},
        {"type": "image", "x": 392, "y": 62, "width": 146, "height": 48, "source": "{{ get_logo_base64(settings.get_logo_path()) if settings.has_logo() and settings.get_logo_path() else '' }}"},
        {"type": "text", "x": 57, "y": 122, "width": 260, "text": "{{ settings.company_name if settings.company_name else 'Your Company Name' }}", "style": {"font": "Helvetica-Bold", "size": 12, "color": "#111827", "align": "left"}},
        {"type": "text", "x": 57, "y": 144, "width": 260, "text": "{{ settings.company_address if settings.company_address else '' }}", "style": {"font": "Helvetica", "size": 9.5, "color": "#6B7280", "align": "left"}},
        {"type": "text", "x": 57, "y": 190, "width": 260, "text": "Bill To:", "style": {"font": "Helvetica-Bold", "size": 10, "color": "#111827", "align": "left"}},
        {"type": "text", "x": 57, "y": 210, "width": 260, "text": "{{ invoice.client_name if invoice.client_name else 'Client Name' }}", "style": {"font": "Helvetica-Bold", "size": 10, "color": "#111827", "align": "left"}},
        {"type": "text", "x": 57, "y": 230, "width": 260, "text": "{{ invoice.client_address }}", "style": {"font": "Helvetica", "size": 9.5, "color": "#6B7280", "align": "left"}},
        {"type": "text", "x": 343, "y": 122, "width": 84, "text": "Invoice #:", "style": {"font": "Helvetica-Bold", "size": 9, "color": "#6B7280", "align": "right"}},
        {"type": "text", "x": 432, "y": 122, "width": 106, "text": "{{ invoice.display_number }}", "style": {"font": "Helvetica-Bold", "size": 9, "color": "#111827", "align": "right"}},
        {"type": "text", "x": 343, "y": 140, "width": 84, "text": "Date:", "style": {"font": "Helvetica-Bold", "size": 9, "color": "#6B7280", "align": "right"}},
        {"type": "text", "x": 432, "y": 140, "width": 106, "text": "{{ format_date(invoice.issue_date) if invoice.issue_date else 'N/A' }}", "style": {"font": "Helvetica", "size": 9, "color": "#111827", "align": "right"}},
        {"type": "text", "x": 343, "y": 158, "width": 84, "text": "Due date:", "style": {"font": "Helvetica-Bold", "size": 9, "color": "#6B7280", "align": "right"}},
        {"type": "text", "x": 432, "y": 158, "width": 106, "text": "{{ format_date(invoice.due_date) if invoice.due_date else 'N/A' }}", "style": {"font": "Helvetica", "size": 9, "color": "#111827", "align": "right"}},
        {"type": "line", "x": 57, "y": 280, "width": 481, "style": {"stroke": "#1B4D89", "strokeWidth": 1}},
        {"type": "table", "x": 57, "y": 292, "width": 481,
         "columns": [
           {"header": "Description", "width": 240, "field": "description", "align": "left"},
           {"header": "Qty", "width": 58, "field": "quantity", "align": "center"},
           {"header": "Unit Price", "width": 90, "field": "unit_price", "align": "right"},
           {"header": "Total", "width": 93, "field": "total_amount", "align": "right"}
         ],
         "data": "{{ invoice.all_line_items }}",
         "row_template": {
           "description": "{{ item.description }}",
           "quantity": "{{ item.quantity }}",
           "unit_price": "{{ format_money(item.unit_price) }}",
           "total_amount": "{{ format_money(item.total_amount) }}"
         },
         "style": {"headerBackground": "#eef3fa", "headerTextColor": "#1B4D89", "rowBackground": "#ffffff", "rowTextColor": "#111827", "borderColor": "#e2e8f0", "borderWidth": 0.5, "altRowBackground": "#f8fafc"}
        },
        {"type": "text", "x": 350, "y": 400, "width": 90, "text": "Subtotal:", "style": {"font": "Helvetica", "size": 9.5, "color": "#6B7280", "align": "right"}},
        {"type": "text", "x": 448, "y": 400, "width": 90, "text": "{{ format_money(invoice.subtotal) }}", "style": {"font": "Helvetica", "size": 9.5, "color": "#111827", "align": "right"}},
        {"type": "text", "x": 350, "y": 420, "width": 90, "text": "Tax:", "style": {"font": "Helvetica", "size": 9.5, "color": "#6B7280", "align": "right"}},
        {"type": "text", "x": 448, "y": 420, "width": 90, "text": "{{ format_money(invoice.tax_amount) }}", "style": {"font": "Helvetica", "size": 9.5, "color": "#111827", "align": "right"}},
        {"type": "line", "x": 350, "y": 440, "width": 188, "style": {"stroke": "#1B4D89", "strokeWidth": 0.8}},
        {"type": "text", "x": 350, "y": 448, "width": 90, "text": "Total due:", "style": {"font": "Helvetica-Bold", "size": 11, "color": "#111827", "align": "right"}},
        {"type": "text", "x": 448, "y": 448, "width": 90, "text": "{{ format_money(invoice.total_amount) }}", "style": {"font": "Helvetica-Bold", "size": 11, "color": "#1B4D89", "align": "right"}},
        {"type": "rectangle", "x": 57, "y": 500, "width": 220, "height": 152, "style": {"fill": "#f8fafc", "stroke": "#e2e8f0", "strokeWidth": 0.5}},
        {"type": "text", "x": 68, "y": 512, "width": 200, "text": "PAYMENT DETAILS", "style": {"font": "Helvetica-Bold", "size": 7.5, "color": "#6B7280", "align": "left"}},
        {"type": "text", "x": 68, "y": 530, "width": 200, "text": "{{ invoice.payment_details_text }}", "style": {"font": "Helvetica", "size": 8.5, "color": "#111827", "align": "left"}},
        {"type": "qr_code", "x": 68, "y": 578, "width": 66, "height": 66, "epc": true},
        {"type": "text", "x": 300, "y": 512, "width": 238, "text": "NOTES", "style": {"font": "Helvetica-Bold", "size": 7.5, "color": "#6B7280", "align": "left"}},
        {"type": "text", "x": 300, "y": 530, "width": 238, "text": "{{ invoice.notes if invoice.notes else 'Thank you for your business!' }}", "style": {"font": "Helvetica", "size": 8.5, "color": "#111827", "align": "left"}},
        {"type": "text", "x": 300, "y": 570, "width": 238, "text": "TERMS", "style": {"font": "Helvetica-Bold", "size": 7.5, "color": "#6B7280", "align": "left"}},
        {"type": "text", "x": 300, "y": 588, "width": 238, "text": "{{ invoice.terms }}", "style": {"font": "Helvetica", "size": 8.5, "color": "#111827", "align": "left"}},
        {"type": "circle", "x": 505, "y": 690, "width": 34, "height": 34, "style": {"fill": "#e8f0fa", "stroke": "#1B4D89", "strokeWidth": 1.2}},
        {"type": "text", "x": 505, "y": 700, "width": 34, "height": 14, "text": "PAID", "style": {"font": "Helvetica-Bold", "size": 7.5, "color": "#1B4D89", "align": "center", "verticalAlign": "middle"}},
        {"type": "barcode", "x": 343, "y": 640, "width": 195, "height": 40, "value": "{{ invoice.display_number }}"}
      ]
    }"##;
    let mut design_doc = base_invoice(false);
    design_doc.logo = Some(logo_svg("#1B4D89", "#E0A030"));
    let design = Design::from_json(design_json).expect("design json");
    let pdf = render_design(&design, &design_doc).expect("design");
    let pngs = preview_design_png(&design, &design_doc, 2.0).expect("png");
    out.save("design-default-visual", &pdf, &pngs);

    // 9. Design with a long table that flows across pages.
    let mut long_doc = design_doc.clone();
    long_doc.lines = long.lines.clone();
    long_doc.subtotal = long.subtotal.clone();
    long_doc.tax_total = Some("8 799.38".into());
    long_doc.taxes = long.taxes.clone();
    long_doc.total = long.total.clone();
    let pdf = render_design(&design, &long_doc).expect("long design");
    let pngs = preview_design_png(&design, &long_doc, 2.0).expect("png");
    out.save("design-long-table", &pdf, &pngs);

    // 10. Reports: time entries, summary with bar chart, time-off form.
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
    rep.footer_text = Some("Time Will Bill".into());
    let mut table = ReportTable::simple(
        &[
            "User", "Client", "Project", "Task", "Time", "Duration", "Notes", "Billable",
        ],
        Vec::new(),
    );
    let weights = [0.09, 0.12, 0.14, 0.10, 0.11, 0.08, 0.30, 0.06];
    for (c, w) in table.columns.iter_mut().zip(weights) {
        c.weight = Some(w);
    }
    table.columns[5].align = Align::Center;
    table.columns[7].align = Align::Center;
    table.rows.push(ReportRow {
        cells: vec!["Monday, 01.12.2026".into()],
        kind: ReportRowKind::Group,
    });
    for i in 0..16 {
        table.rows.push(ReportRow {
            cells: vec![
                "alice".into(),
                "Bluebird Bakery".into(),
                "Website redesign".into(),
                format!("Task {}", i % 3 + 1),
                "09:00 - 11:30".into(),
                "02:30".into(),
                if i % 4 == 0 {
                    "Layout, accessibility review and follow-up notes for the client".into()
                } else {
                    format!("Worked on section {} and checked the build", i + 1)
                },
                if i % 4 == 0 {
                    "—".into()
                } else {
                    "✓".into()
                },
            ],
            kind: ReportRowKind::Normal,
        });
    }
    table.rows.push(ReportRow {
        cells: vec![
            "Subtotal".into(),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
            "40:00".into(),
            "".into(),
            "".into(),
        ],
        kind: ReportRowKind::Total,
    });
    table.rows.push(ReportRow {
        cells: vec!["Tuesday, 02.12.2026".into()],
        kind: ReportRowKind::Group,
    });
    for i in 0..6 {
        table.rows.push(ReportRow {
            cells: vec![
                "alice".into(),
                "Bluebird Bakery".into(),
                "Brand refresh".into(),
                "Workshop".into(),
                "13:00 - 15:00".into(),
                "02:00".into(),
                format!("Review round {} with the bakery team", i + 1),
                "✓".into(),
            ],
            kind: ReportRowKind::Normal,
        });
    }
    table.totals = vec![
        "".into(),
        "".into(),
        "".into(),
        "".into(),
        "".into(),
        "52:00".into(),
        "Total: 22 entries".into(),
        "".into(),
    ];
    rep.sections.push(ReportSection::Table(table));
    let pdf = render_report(&rep).expect("report");
    let pngs = preview_report_png(&rep, 2.0).expect("png");
    out.save("report-time-entries", &pdf, &pngs);

    let mut summary = ReportDoc::new("Summary Report");
    summary.meta_left = vec!["Period: 27/11/2026 to 26/12/2026".into()];
    summary.meta_right = vec!["Generated: 26/12/2026 14:30".into()];
    let mut stats = ReportTable::simple(
        &["Today's Hours", "Week's Hours", "Month's Hours"],
        vec![vec!["2.50 h".into(), "18.00 h".into(), "61.25 h".into()]],
    );
    for c in stats.columns.iter_mut() {
        c.align = Align::Center;
    }
    summary.sections.push(ReportSection::Table(stats));
    summary.sections.push(ReportSection::BarChart(ReportChart {
        title: Some("Top Projects (Last 30 Days)".into()),
        bars: vec![
            ReportBar {
                label: "Website redesign".into(),
                value_text: "42.50 h".into(),
                value: 42.5,
            },
            ReportBar {
                label: "Brand refresh".into(),
                value_text: "18.00 h".into(),
                value: 18.0,
            },
            ReportBar {
                label: "Hosting migration".into(),
                value_text: "6.25 h".into(),
                value: 6.25,
            },
        ],
        ..Default::default()
    }));
    let mut projects = ReportTable::simple(
        &["Project", "Total Hours"],
        vec![
            vec!["Website redesign".into(), "42.50".into()],
            vec!["Brand refresh".into(), "18.00".into()],
            vec!["Hosting migration".into(), "6.25".into()],
        ],
    );
    projects.title = Some("Project list".into());
    projects.columns[1].align = Align::Right;
    projects.columns[0].weight = Some(3.0);
    projects.totals = vec!["Total".into(), "66.75".into()];
    summary.sections.push(ReportSection::Table(projects));
    let pdf = render_report(&summary).expect("summary");
    let pngs = preview_report_png(&summary, 2.0).expect("png");
    out.save("report-summary-bar-chart", &pdf, &pngs);

    let mut form = ReportDoc::new("Time-Off Request Form");
    form.heading = Some("Northwind Studio Ltd".into());
    form.sections
        .push(ReportSection::KeyValues(ReportKeyValues {
            title: None,
            rows: vec![
                ("Employee".into(), "Alice Example".into()),
                ("Email".into(), "alice@northwind.example".into()),
                ("Leave type".into(), "Annual leave".into()),
                ("From".into(), "2026-12-28".into()),
                ("To".into(), "2027-01-02".into()),
                ("Requested hours".into(), "40.00".into()),
                ("Status".into(), "Pending".into()),
            ],
            note: None,
        }));
    form.sections.push(ReportSection::Text(ReportText {
        title: Some("Approval".into()),
        text: "Pending approval.\n\n**Comment:** None yet.".into(),
    }));
    form.sections
        .push(ReportSection::Signature(ReportSignature {
            title: Some("Signatures".into()),
            columns: vec![
                SignatureColumn {
                    title: "Employee signature".into(),
                    lines: vec!["Name: Alice Example".into(), "Date: ____________".into()],
                },
                SignatureColumn {
                    title: "Team lead / approver signature".into(),
                    lines: vec!["Name: ____________".into(), "Date: ____________".into()],
                },
            ],
        }));
    let pdf = render_report(&form).expect("form");
    let pngs = preview_report_png(&form, 2.0).expect("png");
    out.save("report-time-off-form", &pdf, &pngs);

    // 11. Appended receipts (a report page and a picture behind the bill).
    let base = base_invoice(true);
    let base_pdf = render_bill(&base, &Look::new(LookPreset::Modern)).expect("bill");
    let receipt_pdf = render_report(&ReportDoc::new("Receipt — printed cards")).expect("receipt");
    let joined = append_receipts(
        &base_pdf,
        &[Receipt::Pdf(receipt_pdf), Receipt::Image(decorative_png())],
    )
    .expect("join");
    let main_pngs = preview_bill_png(&base, &Look::new(LookPreset::Modern), 2.0).expect("png");
    out.save("receipts-appended", &joined, &main_pngs);

    // 12. ZUGFeRD / Factur-X: PDF/A-3b bill with XML attached.
    let mut a3doc = base_invoice(true);
    a3doc.status = None;
    let mut a3look = Look::new(LookPreset::Modern);
    a3look.pdfa3 = true;
    let a3_pdf = render_bill(&a3doc, &a3look).expect("pdfa3 bill");
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100" xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100">
  <rsm:ExchangedDocumentContext>
    <ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>urn:cen.eu:en16931:2017</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter>
  </rsm:ExchangedDocumentContext>
  <rsm:ExchangedDocument>
    <ram:ID>2026-0042</ram:ID>
    <ram:TypeCode>380</ram:TypeCode>
    <ram:IssueDateTime><udt:DateTimeString xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100" format="102">20261226</udt:DateTimeString></ram:IssueDateTime>
  </rsm:ExchangedDocument>
  <rsm:SupplyChainTradeTransaction>
    <ram:ApplicableHeaderTradeAgreement>
      <ram:SellerTradeParty><ram:Name>Northwind Studio Ltd</ram:Name></ram:SellerTradeParty>
      <ram:BuyerTradeParty><ram:Name>Bluebird Bakery</ram:Name></ram:BuyerTradeParty>
    </ram:ApplicableHeaderTradeAgreement>
    <ram:ApplicableHeaderTradeSettlement>
      <ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>
      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>
        <ram:LineTotalAmount>1232.50</ram:LineTotalAmount>
        <ram:TaxBasisTotalAmount>1232.50</ram:TaxBasisTotalAmount>
        <ram:TaxTotalAmount currencyID="EUR">234.18</ram:TaxTotalAmount>
        <ram:GrandTotalAmount>1466.68</ram:GrandTotalAmount>
        <ram:DuePayableAmount>1466.68</ram:DuePayableAmount>
      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>
    </ram:ApplicableHeaderTradeSettlement>
  </rsm:SupplyChainTradeTransaction>
</rsm:CrossIndustryInvoice>
"#;
    let zugferd = embed_xml(&a3_pdf, xml, &XmlEmbed::default()).expect("embed xml");
    let a3_pngs = preview_bill_png(&a3doc, &a3look, 2.0).expect("png");
    out.save("zugferd-facturx-pdfa3", &zugferd, &a3_pngs);

    let png_count = fs::read_dir(dir.join("png"))
        .map(|d| d.count())
        .unwrap_or(0);
    println!(
        "\nDone: {} files in {}",
        png_count,
        dir.join("png").display()
    );
}
