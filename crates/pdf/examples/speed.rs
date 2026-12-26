use std::time::Instant;
use twb_pdf::*;

fn main() {
    let seller = Party {
        name: "Northwind Studio Ltd".into(),
        address: "12 Harbour Road\nBristol BS1 4AA".into(),
        ..Default::default()
    };
    let buyer = Party {
        name: "Bluebird Bakery".into(),
        address: "8 Market Street\nBristol BS1 1JQ".into(),
        ..Default::default()
    };
    let mut doc = BillDoc::invoice("2026-0042", seller, buyer);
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
            description: "Hosting".into(),
            quantity: Some("1".into()),
            unit_price: Some("45.00".into()),
            amount: "45.00".into(),
            kind: "manual".into(),
            ..Default::default()
        },
    ];
    doc.subtotal = Some("1 232.50".into());
    doc.taxes = vec![TaxLine {
        rate: Some("19".into()),
        amount: "234.18".into(),
        ..Default::default()
    }];
    doc.total = "1 466.68".into();
    doc.payment_details = Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L".into());
    doc.notes = Some("Thank you for your business.".into());
    doc.terms = Some("Payment due within 30 days.".into());
    let look = Look::new(LookPreset::Modern);
    let _ = render_bill(&doc, &look).expect("warmup");
    let mut times = Vec::new();
    for i in 0..20 {
        doc.number = format!("2026-{:04}", 100 + i);
        doc.lines[0].description = format!("Design work — landing page (revision {i})");
        let t = Instant::now();
        let pdf = render_bill(&doc, &look).expect("render");
        std::hint::black_box(pdf.len());
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let pages = lopdf::Document::load_mem(&render_bill(&doc, &look).unwrap())
        .unwrap()
        .get_pages()
        .len();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    println!("pages: {pages}");
    println!(
        "min {:.1} ms, median {:.1} ms, avg {:.1} ms, max {:.1} ms",
        times[0],
        times[times.len() / 2],
        avg,
        times[times.len() - 1]
    );
}
