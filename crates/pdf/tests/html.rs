//! HTML/CSS/Jinja invoice templates (old `app/utils/invoice_pdf_html.py`).

use serde_json::json;
use twb_pdf::{
    builtin_html, render_html_bill, render_html_preview, render_html_source,
    validate_html_template, BillDoc, BillLine, Party, TaxLine,
};

fn bill() -> BillDoc {
    let mut doc = BillDoc::invoice(
        "INV-1001",
        Party {
            name: "Northwind LLC".into(),
            address: "1 Example Street".into(),
            tax_id: Some("400".into()),
            vat_number: Some("GB123456789".into()),
            registration_number: Some("REG-7".into()),
            email: Some("billing@seller.example".into()),
            phone: Some("+44 20 555 0100".into()),
            website: Some("seller.example".into()),
            bank_details: Some("Bank of Example\nIBAN GE00".into()),
            ..Party::default()
        },
        Party {
            name: "Acme Ltd".into(),
            address: "Street 1".into(),
            email: Some("accounts@client.example".into()),
            vat_number: Some("DE1".into()),
            registration_number: Some("HRB 2".into()),
            phone: Some("+49 30 555 0100".into()),
            contact_person: Some("Ms Buyer".into()),
            bank_details: Some("Acme Bank\nIBAN DE00".into()),
            ..Party::default()
        },
    );
    doc.raw_number = Some("INV-1".into());
    doc.issue_date = "01/01/2027".into();
    doc.issue_date_iso = Some("2027-01-01".into());
    doc.due_date = Some("31/01/2027".into());
    doc.due_date_iso = Some("2027-01-31".into());
    doc.currency = "EUR".into();
    doc.lines.push(BillLine {
        description: "Consulting".into(),
        quantity: Some("1".into()),
        unit_price: Some("16666.66".into()),
        amount: "16666.66".into(),
        kind: "time".into(),
        ..BillLine::default()
    });
    doc.subtotal = Some("16666.66".into());
    doc.tax_total = Some("0.00".into());
    doc.taxes.push(TaxLine {
        rate: Some("0".into()),
        amount: "0.00".into(),
        ..TaxLine::default()
    });
    doc.total = "16666.66".into();
    doc.outstanding = Some("16666.66".into());
    doc.notes = Some("Purpose".into());
    doc.terms = Some("Terms".into());
    doc.payment_details = Some("Bank of Example\nIBAN GE00".into());
    doc.payment_date_iso = Some("2027-01-05".into());
    doc.payment_method = Some("Bank transfer".into());
    doc.payment_status = Some("partially_paid".into());
    doc.payment_reference = Some("REF-1".into());
    doc.payment_notes = Some("Paid part".into());
    doc.today_iso = Some("2027-01-10".into());
    doc
}

const TEMPLATE: &str = r#"<!DOCTYPE html><html><head><style>@page { size: {{ page_size }} }</style></head><body>
<h1>Invoice {{ invoice.invoice_number }}</h1>
<p>{{ seller.name }} / {{ buyer.name }}</p>
{% for row in rows %}<div class="row">{{ row.description }} {{ money(row.total) }}</div>{% endfor %}
<p class="total">{{ currency }} {{ money(total) }}</p>
<pre>{{ payment_details }}</pre>
</body></html>"#;

#[test]
fn formatters_match_the_old_program() {
    let source = "{{ money(16666.66) }}|{{ money(16666.66, '.', 2) }}|{{ money(none) }}|{{ qty(24.50) }}|{{ doc_date('2026-10-30') }}|{{ doc_date('2026-10-30', '%d.%m.%Y') }}|{{ lines('a <b>\\nc') }}|{{ paragraphs('one\\n\\ntwo\\nthree') }}|{{ format_tax_rate(8.875) }}";
    let html = render_html_source(source, &json!({}), true, "%d/%m/%Y", "EUR").unwrap();
    assert_eq!(html, "16\u{00a0}666.66|16.666.66|0.00|24.5|30/10/2026|30.10.2026|a &lt;b&gt;<br>c|<p>one</p><p>two<br>three</p>|8.875");
}

#[test]
fn render_uses_payment_details_and_autoescapes() {
    let mut doc = bill();
    doc.buyer.name = "<script>x</script>".into();
    let html = render_html_preview(&doc, TEMPLATE, "A4", "%d/%m/%Y", None).unwrap();
    assert!(html.contains("Invoice INV-1"), "{html}");
    assert!(html.contains("EUR 16\u{00a0}666.66"), "{html}");
    assert!(html.contains("Bank of Example"), "{html}");
    assert!(!html.contains("<script>x</script>"), "{html}");
    assert!(html.contains("&lt;script&gt;x&lt;/script&gt;"), "{html}");
}

#[test]
fn sandbox_blocks_python_internals_and_unsafe_attributes() {
    let err = render_html_source(
        "{{ ''.__class__.__mro__[1].__subclasses__() }}",
        &json!({}),
        false,
        "%d/%m/%Y",
        "EUR",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Not allowed in a template"),
        "{err}"
    );
    let err = render_html_source(
        "{{ buyer._private }}",
        &json!({"buyer": {"_private": "x"}}),
        false,
        "%d/%m/%Y",
        "EUR",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Not allowed in a template"),
        "{err}"
    );
}

#[test]
fn validate_reports_line_and_hint() {
    let source = "<p>{{ buyer.name }}</p>\n<p>{{ buyer.vat }}</p>";
    let err = validate_html_template(&bill(), source, "A4", "%d/%m/%Y", None).unwrap_err();
    let (message, line, hint) = err.template_parts().expect("template error");
    assert_eq!(line, Some(2), "{message} {line:?}");
    assert!(message.contains("buyer.vat"), "{message}");
    assert_eq!(hint, Some("buyer.tax_id"));
}

#[test]
fn validate_rejects_syntax_errors_and_big_files() {
    let err =
        validate_html_template(&bill(), "<p>\n{% if x %}", "A4", "%d/%m/%Y", None).unwrap_err();
    let (message, line, _) = err.template_parts().expect("template error");
    assert!(line.is_some(), "{message} {line:?}");
    let big = "x".repeat(512 * 1024 + 1);
    assert!(validate_html_template(&bill(), &big, "A4", "%d/%m/%Y", None).is_err());
}

#[test]
fn builtin_simple_renders_to_pdf() {
    let source = builtin_html("simple").expect("built-in simple");
    let pdf = render_html_bill(&bill(), source, "A4", "%d/%m/%Y", None).expect("pdf");
    assert_eq!(&pdf[..5], b"%PDF-");
}

#[test]
fn old_names_and_helpers_print_on_the_pdf_context() {
    let doc = bill();
    let html = render_html_preview(
        &doc,
        "{{ buyer.tax_id }}|{{ buyer.vat_number }}|{{ seller.tax_id }}|{{ seller.vat_number }}|{{ format_tax_rate(tax_rate) }}|{{ has_second_tax }}|{{ tax_amount }}|{{ tax_rate }}|{{ tax_lines[0].kind }}|{{ buyer.bank_info }}|{{ invoice.payment_method }}|{{ invoice.payment_status }}|{{ invoice.amount_paid }}|{{ invoice.outstanding_amount }}|{{ invoice.client.contact_person }}|{{ invoice.client.phone }}|{{ doc_date(invoice.payment_date) }}|{{ doc_date(now) }}",
        "A4",
        "%d/%m/%Y",
        None,
    )
    .unwrap();
    assert_eq!(html, "DE1|DE1|400|GB123456789|0|False|0.0|0.0|first|Acme Bank\nIBAN DE00|Bank transfer|partially_paid|0.0|16666.66|Ms Buyer|+49 30 555 0100|05/01/2027|10/01/2027", "{html}");
}

#[test]
fn no_file_or_network_is_read_and_small_data_pictures_work() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let source = format!(
        r#"<html><head><link rel="stylesheet" href="file:///etc/passwd">
        <link rel="stylesheet" href="https://example.com/x.css">
        <style>@import url("https://example.com/y.css"); @font-face {{ font-family: "Evil"; src: url("file:///etc/passwd"); }}
        body {{ font-family: "Evil", Helvetica; }}</style></head>
        <body><p>Safe text</p><img src="file:///etc/passwd"><img src="https://example.com/x.png">
        <img src="data:image/png;base64,{png}"></body></html>"#
    );
    let pdf = render_html_bill(&bill(), &source, "A4", "%d/%m/%Y", None).expect("pdf");
    assert_eq!(&pdf[..5], b"%PDF-");

    let mut big_doc = bill();
    big_doc.lines[0].description = format!(
        "data:image/png;base64,{}",
        "A".repeat(1024 * 1024 * 4 / 3 + 200)
    );
    let err = render_html_bill(
        &big_doc,
        "<img src=\"{{ rows[0].description }}\">",
        "A4",
        "%d/%m/%Y",
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("data: URI too large"), "{err}");
}

#[test]
fn long_tables_flow_over_pages_and_page_size_follows_the_request() {
    let mut doc = bill();
    for i in 0..120 {
        doc.lines.push(BillLine {
            description: format!("Line {i}"),
            quantity: Some("1".into()),
            unit_price: Some("10.00".into()),
            amount: "10.00".into(),
            kind: "manual".into(),
            ..BillLine::default()
        });
    }
    let source = builtin_html("simple").unwrap();
    let pdf = render_html_bill(&doc, source, "Letter", "%d/%m/%Y", None).expect("pdf");
    let parsed = lopdf::Document::load_mem(&pdf).expect("read pdf");
    let pages = parsed.get_pages();
    assert!(pages.len() > 1, "pages: {}", pages.len());
    let (_, page_id) = pages.iter().next().unwrap();
    let page = parsed.get_object(*page_id).unwrap().as_dict().unwrap();
    let media = page.get(b"MediaBox").unwrap().as_array().unwrap();
    let width = media[2].as_float().unwrap_or(0.0);
    let height = media[3].as_float().unwrap_or(0.0);
    assert!((width - 612.0).abs() < 1.0, "width {width}");
    assert!((height - 792.0).abs() < 1.0, "height {height}");
}

#[test]
fn scripts_never_run_and_still_print_a_pdf() {
    let source = r#"<html><body><p>Before</p><script>document.body.innerText = "SCRIPT RAN";</script><script>var x = "{{ invoice.display_number }}";</script><p>After {{ invoice.display_number }}</p></body></html>"#;
    let html = render_html_preview(&bill(), source, "A4", "%d/%m/%Y", None).unwrap();
    assert!(html.contains("Before"));
    let pdf = render_html_bill(&bill(), source, "A4", "%d/%m/%Y", None).expect("pdf");
    assert_eq!(&pdf[..5], b"%PDF-");
}

#[test]
fn builtin_simple_prints_the_old_text_and_sums() {
    let mut doc = bill();
    doc.lines = vec![
        BillLine {
            description: "Design work".into(),
            quantity: Some("1".into()),
            unit_price: Some("100.00".into()),
            amount: "100.00".into(),
            kind: "time".into(),
            ..BillLine::default()
        },
        BillLine {
            description: "Hosting".into(),
            quantity: Some("2".into()),
            unit_price: Some("50.00".into()),
            amount: "100.00".into(),
            kind: "manual".into(),
            ..BillLine::default()
        },
    ];
    doc.subtotal = Some("200.00".into());
    doc.tax_total = Some("52.00".into());
    doc.taxes = vec![
        TaxLine {
            rate: Some("20".into()),
            amount: "40.00".into(),
            compound: false,
            taxable: None,
            label: None,
            kind: None,
        },
        TaxLine {
            rate: Some("5".into()),
            amount: "12.00".into(),
            compound: true,
            taxable: None,
            label: None,
            kind: None,
        },
    ];
    doc.total = "252.00".into();
    doc.outstanding = Some("202.00".into());
    doc.terms = Some("Payment within 30 days".into());
    let html = render_html_preview(
        &doc,
        builtin_html("simple").unwrap(),
        "A4",
        "%d/%m/%Y",
        None,
    )
    .unwrap();
    for needle in [
        "Invoice",
        "INV-1",
        "Northwind LLC",
        "1 Example Street",
        "Tax ID: 400",
        "+44 20 555 0100",
        "billing@seller.example",
        "01/01/2027",
        "31/01/2027",
        "Bill to",
        "Acme Ltd",
        "Street 1",
        "Tax ID: DE1",
        "accounts@client.example",
        "Notes",
        "Purpose",
        "#",
        "Description",
        "Hours",
        "Rate",
        "Amount, EUR",
        "Design work",
        "1",
        "100.00",
        "Hosting",
        "2",
        "50.00",
        "Subtotal",
        "200.00",
        "VAT 20%",
        "40.00",
        "Second tax 5% (compound)",
        "12.00",
        "Total due",
        "EUR 252.00",
        "Payment details",
        "Bank of Example",
        "IBAN GE00",
        "Terms",
        "Payment within 30 days",
    ] {
        assert!(html.contains(needle), "missing {needle:?} in {html}");
    }
}

#[test]
fn logo_png_and_svg_are_embedded_from_the_program() {
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();
    let source = r#"<html><body>{% if seller.logo %}<img src="{{ seller.logo }}" alt="Logo">{% endif %}<p>{{ invoice.display_number }}</p></body></html>"#;
    let pdf = render_html_bill(
        &bill(),
        source,
        "A4",
        "%d/%m/%Y",
        Some(&twb_pdf::ImageData::png(png.clone())),
    )
    .expect("png logo");
    assert_eq!(&pdf[..5], b"%PDF-");
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#123456"/></svg>"##;
    let pdf = render_html_bill(
        &bill(),
        source,
        "A4",
        "%d/%m/%Y",
        Some(&twb_pdf::ImageData::svg(svg.to_vec())),
    )
    .expect("svg logo");
    assert_eq!(&pdf[..5], b"%PDF-");

    // Without @page the requested paper size is used.
    let pdf = render_html_bill(
        &bill(),
        "<p>{{ invoice.display_number }}</p>",
        "Letter",
        "%d/%m/%Y",
        None,
    )
    .expect("letter");
    let parsed = lopdf::Document::load_mem(&pdf).expect("read pdf");
    let (_, page_id) = parsed.get_pages().into_iter().next().unwrap();
    let page = parsed.get_object(page_id).unwrap().as_dict().unwrap();
    let media = page.get(b"MediaBox").unwrap().as_array().unwrap();
    let width = media[2].as_float().unwrap_or(0.0);
    assert!((width - 612.0).abs() < 1.0, "width {width}");
}
