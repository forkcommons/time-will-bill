//! The data types that go in and out of the PDF crate.
//!
//! All money, hours and percentages arrive as finished text. The crate never does
//! money math: it only places the text the caller gives it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Page and look
// ---------------------------------------------------------------------------

/// Standard page sizes. Sizes in millimetres match `pdf_template_schema.py`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageSize {
    #[default]
    A4,
    A5,
    A3,
    Letter,
    Legal,
    Tabloid,
}

impl PageSize {
    /// Width and height in points (1 pt = 1/72 inch), as used by the old templates.
    pub fn points(self) -> (f32, f32) {
        let (w, h) = match self {
            PageSize::A4 => (210.0, 297.0),
            PageSize::A5 => (148.0, 210.0),
            PageSize::A3 => (297.0, 420.0),
            PageSize::Letter => (216.0, 279.0),
            PageSize::Legal => (216.0, 356.0),
            PageSize::Tabloid => (279.0, 432.0),
        };
        (w / 25.4 * 72.0, h / 25.4 * 72.0)
    }

    /// Typst paper name for this page size.
    pub fn typst_name(self) -> &'static str {
        match self {
            PageSize::A4 => "a4",
            PageSize::A5 => "a5",
            PageSize::A3 => "a3",
            PageSize::Letter => "us-letter",
            PageSize::Legal => "us-legal",
            PageSize::Tabloid => "tabloid",
        }
    }

    /// Page size from the old template JSON names (`A4`, `Letter`, ...).
    pub fn from_name(name: &str) -> PageSize {
        match name.trim().to_ascii_lowercase().as_str() {
            "a5" => PageSize::A5,
            "a3" => PageSize::A3,
            "letter" => PageSize::Letter,
            "legal" => PageSize::Legal,
            "tabloid" => PageSize::Tabloid,
            _ => PageSize::A4,
        }
    }
}

/// Margins in millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Margins {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: 20.0,
            right: 20.0,
            bottom: 20.0,
            left: 20.0,
        }
    }
}

impl Margins {
    pub fn all(mm: f32) -> Self {
        Self {
            top: mm,
            right: mm,
            bottom: mm,
            left: mm,
        }
    }
}

/// One of the four built-in looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookPreset {
    /// Serif type, navy accent, classic invoice rules.
    Classic,
    /// Clean sans type, blue accent.
    #[default]
    Modern,
    /// Near-black and white, thin rules, lots of air.
    Minimal,
    /// Sans type, warm terracotta accent and cream panels.
    Warm,
}

/// Body type family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontChoice {
    #[default]
    Sans,
    Serif,
}

/// How a bill, quote or credit note looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub preset: LookPreset,
    /// Overrides the preset accent colour (`#rrggbb` or `#rgb`).
    pub accent: Option<String>,
    /// Overrides the preset body font.
    pub font: Option<FontChoice>,
    pub page_size: PageSize,
    /// Overrides the preset margins (millimetres).
    pub margins_mm: Option<Margins>,
    /// Draw the logo from `BillDoc::logo`.
    pub show_logo: bool,
    /// Draw the payment QR from `BillDoc::payment_qr` (or an EPC QR when bank data is present).
    pub show_qr: bool,
    /// Draw the status stamp from `BillDoc::status`.
    pub show_stamp: bool,
    /// Draw "Page x of y" in the footer.
    pub page_numbers: bool,
    /// Small footer line on every page (the old `pdf_credit_line`, off by default).
    pub footer_text: Option<String>,
    /// Write PDF/A-3b straight from Typst (needed before `embed_xml` for strict PDF/A-3 files).
    pub pdfa3: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            preset: LookPreset::Modern,
            accent: None,
            font: None,
            page_size: PageSize::A4,
            margins_mm: None,
            show_logo: true,
            show_qr: true,
            show_stamp: true,
            page_numbers: true,
            footer_text: None,
            pdfa3: false,
        }
    }
}

impl Look {
    pub fn new(preset: LookPreset) -> Self {
        Self {
            preset,
            ..Default::default()
        }
    }

    /// Normalised accent colour (`#rrggbb`).
    pub fn resolved_accent(&self) -> String {
        if let Some(c) = self.accent.as_deref().and_then(normalize_color) {
            return c;
        }
        match self.preset {
            LookPreset::Classic => "#1B3A5C".to_string(),
            LookPreset::Modern => "#1B4D89".to_string(),
            LookPreset::Minimal => "#111827".to_string(),
            LookPreset::Warm => "#A84A24".to_string(),
        }
    }

    pub fn resolved_font(&self) -> FontChoice {
        self.font.unwrap_or(match self.preset {
            LookPreset::Classic => FontChoice::Serif,
            _ => FontChoice::Sans,
        })
    }

    pub fn resolved_margins(&self) -> Margins {
        self.margins_mm.unwrap_or(match self.preset {
            LookPreset::Classic => Margins {
                top: 20.0,
                right: 20.0,
                bottom: 20.0,
                left: 20.0,
            },
            LookPreset::Modern => Margins {
                top: 18.0,
                right: 16.0,
                bottom: 18.0,
                left: 16.0,
            },
            LookPreset::Minimal => Margins {
                top: 22.0,
                right: 22.0,
                bottom: 22.0,
                left: 22.0,
            },
            LookPreset::Warm => Margins {
                top: 18.0,
                right: 18.0,
                bottom: 18.0,
                left: 18.0,
            },
        })
    }
}

// ---------------------------------------------------------------------------
// Images
// ---------------------------------------------------------------------------

/// Picture format. The bytes are always given by the caller; the crate never reads files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png,
    Jpg,
    Svg,
}

/// A picture in memory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageData {
    pub format: ImageFormat,
    /// File bytes (PNG, JPEG) or SVG text.
    pub bytes: Vec<u8>,
}

impl ImageData {
    pub fn png(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            format: ImageFormat::Png,
            bytes: bytes.into(),
        }
    }
    pub fn jpg(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            format: ImageFormat::Jpg,
            bytes: bytes.into(),
        }
    }
    pub fn svg(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            format: ImageFormat::Svg,
            bytes: bytes.into(),
        }
    }

    pub fn extension(&self) -> &'static str {
        match self.format {
            ImageFormat::Png => "png",
            ImageFormat::Jpg => "jpg",
            ImageFormat::Svg => "svg",
        }
    }
}

/// An extra picture placed on a bill page, measured in millimetres from the top-left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlacedImage {
    /// Optional name, also used by designs that refer to the picture.
    #[serde(default)]
    pub name: String,
    pub image: ImageData,
    pub x_mm: f32,
    pub y_mm: f32,
    /// Width in mm; when `None`, the natural aspect ratio is kept.
    #[serde(default)]
    pub width_mm: Option<f32>,
    /// Height in mm; when `None`, the natural aspect ratio is kept.
    #[serde(default)]
    pub height_mm: Option<f32>,
    /// 0.0 to 1.0.
    #[serde(default = "one")]
    pub opacity: f32,
    /// Put the picture on every page instead of only the first.
    #[serde(default)]
    pub on_every_page: bool,
}

fn one() -> f32 {
    1.0
}

// ---------------------------------------------------------------------------
// Bill, quote, credit note
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillKind {
    #[default]
    Invoice,
    Quote,
    CreditNote,
}

/// Status shown as a stamp. Text comes from [`BillLabels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillStatus {
    Draft,
    Sent,
    Paid,
    Overdue,
    Cancelled,
    #[serde(alias = "written-off", alias = "writtenoff")]
    WrittenOff,
}

/// A company or client block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Party {
    pub name: String,
    pub address: String,
    pub tax_id: Option<String>,
    pub vat_number: Option<String>,
    pub registration_number: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub country: Option<String>,
    pub bank_details: Option<String>,
    /// A named person at this company (client field `contact_person`).
    pub contact_person: Option<String>,
}

/// Project block printed beside the client (old `invoice.project`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectInfo {
    pub name: String,
    pub code: Option<String>,
    pub description: Option<String>,
    pub billing_ref: Option<String>,
}

/// One line of a bill, quote or credit note.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BillLine {
    pub description: String,
    /// Finished text, e.g. `24.50`.
    pub quantity: Option<String>,
    /// Finished text, e.g. `95.00`.
    pub unit_price: Option<String>,
    /// Finished text, line total.
    pub amount: String,
    /// `time`, `manual_hours`, `manual`, `cost`, `goods`, `expense` (old `invoice_html.py` kinds).
    pub kind: String,
    /// Optional small print under the description.
    pub note: Option<String>,
    /// Used by designs that print an expense table (`title`, `expense_date`, `category`).
    pub title: Option<String>,
    pub date: Option<String>,
    pub category: Option<String>,
}

impl BillLine {
    pub fn is_hours(&self) -> bool {
        matches!(self.kind.as_str(), "time" | "manual_hours")
    }
}

/// A labelled amount line (discount, payment, tax, ...).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmountLine {
    pub label: Option<String>,
    /// Finished text.
    pub amount: String,
}

/// One tax line. Two taxes print as two lines.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaxLine {
    /// Label such as `VAT` or `Second tax`. Defaults to the label in [`BillLabels`].
    pub label: Option<String>,
    /// Finished rate text, e.g. `19` or `8.875`.
    pub rate: Option<String>,
    /// Finished amount text.
    pub amount: String,
    /// Finished taxable amount, printed as small print when set (credit notes).
    pub taxable: Option<String>,
    /// Second tax on top of the first (compound).
    pub compound: bool,
    /// `first` or `second`; `None` means by position (older callers).
    pub kind: Option<String>,
}

/// Payment QR code content: EPC/GiroCode bank transfer or a web address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentQr {
    /// EPC QR (SEPA credit transfer, version 002). `amount` must be finished text with a
    /// dot decimal separator and two decimals, e.g. `"123.45"`; it is placed after `EUR`.
    Epc {
        name: String,
        iban: String,
        #[serde(default)]
        bic: String,
        amount: String,
        #[serde(default)]
        remittance: String,
    },
    /// A web address (for example a payment link).
    Url { url: String },
}

impl PaymentQr {
    /// Payload text encoded in the QR code. Matches the old `build_epc_sepa_qr_payload`.
    pub fn payload(&self) -> String {
        match self {
            PaymentQr::Epc {
                name,
                iban,
                bic,
                amount,
                remittance,
            } => {
                let amount = amount.trim();
                let amount_line = if amount.starts_with("EUR") {
                    amount.to_string()
                } else {
                    format!("EUR{amount}")
                };
                [
                    "BCD".to_string(),
                    "002".to_string(),
                    "1".to_string(),
                    "SCT".to_string(),
                    bic.replace(' ', ""),
                    name.trim().to_string(),
                    iban.replace(' ', ""),
                    amount_line,
                    String::new(),
                    String::new(),
                    remittance.trim().to_string(),
                ]
                .join("\n")
            }
            PaymentQr::Url { url } => url.trim().to_string(),
        }
    }
}

/// Signature line block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signature {
    /// Caption under the line, e.g. `Signature`.
    pub label: String,
    /// Optional typed name under the caption.
    pub name: Option<String>,
    /// Optional date shown beside the name.
    pub date: Option<String>,
    /// Line length in millimetres.
    pub line_width_mm: f32,
}

impl Default for Signature {
    fn default() -> Self {
        Self {
            label: String::new(),
            name: None,
            date: None,
            line_width_mm: 62.0,
        }
    }
}

/// All visible words on a bill, quote or credit note. Defaults are English.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BillLabels {
    pub invoice_title: String,
    pub quote_title: String,
    pub credit_note_title: String,
    pub bill_to: String,
    pub prepared_for: String,
    pub number: String,
    pub quote_number: String,
    pub credit_number: String,
    pub issue_date: String,
    pub due_date: String,
    pub valid_until: String,
    pub description: String,
    pub quantity: String,
    pub hours: String,
    pub unit_price: String,
    pub amount: String,
    pub subtotal: String,
    pub discount: String,
    pub tax: String,
    pub second_tax: String,
    pub total_due: String,
    pub total_credit: String,
    pub paid: String,
    pub balance_due: String,
    pub payment_details: String,
    pub notes: String,
    pub terms: String,
    pub original_invoice: String,
    pub reason: String,
    pub project: String,
    pub page: String,
    pub of: String,
    pub signature: String,
    pub date: String,
    pub draft: String,
    pub paid_stamp: String,
    pub overdue: String,
    pub written_off: String,
    pub no_items: String,
}

impl Default for BillLabels {
    fn default() -> Self {
        Self {
            invoice_title: "Invoice".into(),
            quote_title: "Quote".into(),
            credit_note_title: "Credit note".into(),
            bill_to: "Bill to".into(),
            prepared_for: "Prepared for".into(),
            number: "Invoice #".into(),
            quote_number: "Quote #".into(),
            credit_number: "Credit note #".into(),
            issue_date: "Issue date".into(),
            due_date: "Due date".into(),
            valid_until: "Valid until".into(),
            description: "Description".into(),
            quantity: "Qty".into(),
            hours: "Hours".into(),
            unit_price: "Unit price".into(),
            amount: "Amount".into(),
            subtotal: "Subtotal".into(),
            discount: "Discount".into(),
            tax: "Tax".into(),
            second_tax: "Second tax".into(),
            total_due: "Total due".into(),
            total_credit: "Total credit".into(),
            paid: "Paid".into(),
            balance_due: "Balance due".into(),
            payment_details: "Payment details".into(),
            notes: "Notes".into(),
            terms: "Terms".into(),
            original_invoice: "Original invoice".into(),
            reason: "Reason".into(),
            project: "Project".into(),
            page: "Page".into(),
            of: "of".into(),
            signature: "Signature".into(),
            date: "Date".into(),
            draft: "DRAFT".into(),
            paid_stamp: "PAID".into(),
            overdue: "OVERDUE".into(),
            written_off: "WRITTEN OFF".into(),
            no_items: "No items".into(),
        }
    }
}

/// Everything a bill, quote or credit note prints.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BillDoc {
    pub kind: BillKind,
    /// Printed number (`2026-0042`).
    pub number: String,
    /// Finished date text; the crate prints it as given.
    pub issue_date: String,
    pub due_date: Option<String>,
    /// Credit note / quote reference (old invoice `display_number`).
    pub reference: Option<String>,
    /// Credit note reason.
    pub reason: Option<String>,
    /// Status stamp. `None` prints no stamp.
    pub status: Option<BillStatus>,
    /// Currency code printed next to the total (`EUR`, `USD`, ...).
    pub currency: String,
    /// Right-to-left page direction (Arabic, Hebrew).
    pub rtl: bool,
    pub seller: Party,
    pub buyer: Party,
    pub project: Option<ProjectInfo>,
    /// Id of the project, for `invoice.project.id` (old designer field).
    pub project_id: Option<i64>,
    pub lines: Vec<BillLine>,
    /// Print the quantity column (default true).
    pub show_quantity: bool,
    /// Print the unit price column (default true).
    pub show_unit_price: bool,
    /// Column header for the quantity column; defaults to `labels.quantity`.
    pub quantity_label: Option<String>,
    pub subtotal: Option<String>,
    pub discount: Option<AmountLine>,
    /// Total tax text, for designs that print one tax line (old `invoice.tax_amount`).
    pub tax_total: Option<String>,
    pub taxes: Vec<TaxLine>,
    /// Overrides `labels.total_due` / `labels.total_credit`.
    pub total_label: Option<String>,
    pub total: String,
    /// Part payments already received.
    pub payments: Vec<AmountLine>,
    pub amount_paid: Option<AmountLine>,
    pub balance_due: Option<AmountLine>,
    pub payment_details: Option<String>,
    pub payment_qr: Option<PaymentQr>,
    /// Payment fields of the bill, as finished text. Empty when they are not set.
    pub payment_date: Option<String>,
    pub payment_method: Option<String>,
    /// `unpaid`, `partially_paid`, `fully_paid`, `overpaid` (old `payment_status`).
    pub payment_status: Option<String>,
    pub payment_reference: Option<String>,
    pub payment_notes: Option<String>,
    /// What is still open: total + late fee - paid - credited. Finished text.
    pub outstanding: Option<String>,
    /// The bill's own number before a printed number was chosen (old `invoice_number`).
    pub raw_number: Option<String>,
    /// Dates in ISO form (`YYYY-MM-DD`) for the HTML helpers, next to the finished texts.
    pub issue_date_iso: Option<String>,
    pub due_date_iso: Option<String>,
    pub payment_date_iso: Option<String>,
    /// Finished date texts of when the bill was made and changed, and today (`now`).
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub today: Option<String>,
    pub today_iso: Option<String>,
    /// Notes; simple formatting: blank line = new paragraph, single line break, `**bold**`, `*italic*`.
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub signature: Option<Signature>,
    pub logo: Option<ImageData>,
    /// Extra decorative pictures.
    pub pictures: Vec<PlacedImage>,
    pub labels: BillLabels,
}

impl BillDoc {
    pub fn invoice(number: impl Into<String>, seller: Party, buyer: Party) -> Self {
        Self {
            seller,
            buyer,
            number: number.into(),
            show_quantity: true,
            show_unit_price: true,
            labels: BillLabels::default(),
            ..Default::default()
        }
    }

    /// Default title for the kind, or the kind-specific label.
    pub fn title(&self) -> String {
        match self.kind {
            BillKind::Invoice => self.labels.invoice_title.clone(),
            BillKind::Quote => self.labels.quote_title.clone(),
            BillKind::CreditNote => self.labels.credit_note_title.clone(),
        }
    }

    pub fn number_label(&self) -> &str {
        match self.kind {
            BillKind::Invoice => &self.labels.number,
            BillKind::Quote => &self.labels.quote_number,
            BillKind::CreditNote => &self.labels.credit_number,
        }
    }

    pub fn buyer_label(&self) -> &str {
        match self.kind {
            BillKind::Quote => &self.labels.prepared_for,
            _ => &self.labels.bill_to,
        }
    }

    pub fn due_label(&self) -> &str {
        match self.kind {
            BillKind::Quote => &self.labels.valid_until,
            _ => &self.labels.due_date,
        }
    }

    pub fn total_label(&self) -> &str {
        if let Some(t) = &self.total_label {
            return t;
        }
        match self.kind {
            BillKind::CreditNote => &self.labels.total_credit,
            _ => &self.labels.total_due,
        }
    }

    pub fn stamp_text(&self) -> Option<&str> {
        self.status.and_then(|s| match s {
            BillStatus::Draft => Some(self.labels.draft.as_str()),
            BillStatus::Paid => Some(self.labels.paid_stamp.as_str()),
            BillStatus::Overdue => Some(self.labels.overdue.as_str()),
            BillStatus::WrittenOff => Some(self.labels.written_off.as_str()),
            BillStatus::Sent | BillStatus::Cancelled => None,
        })
    }
}

// ---------------------------------------------------------------------------
// Design (old free-placement template JSON)
// ---------------------------------------------------------------------------

/// Old ReportLab template JSON. See `DESIGN.md` for every supported element and property.
///
/// Build it with [`Design::from_json`] (lenient number parsing, unknown element types
/// skipped), or build the structs by hand and put named [`DesignAsset`] pictures in
/// `assets` so image elements have something to show without files or network.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Design {
    pub page: DesignPage,
    pub elements: Vec<Element>,
    #[serde(skip)]
    pub assets: Vec<DesignAsset>,
}

/// A named picture for design image elements.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DesignAsset {
    pub name: String,
    pub image: ImageData,
}

impl DesignAsset {
    pub fn new(name: impl Into<String>, image: ImageData) -> Self {
        Self {
            name: name.into(),
            image,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DesignPage {
    pub size: String,
    pub margin: Margins,
}

impl Default for DesignPage {
    fn default() -> Self {
        Self {
            size: "A4".into(),
            margin: Margins::default(),
        }
    }
}

/// One element of a design. `x`/`y` are points from the top-left of the page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Element {
    Text(DesignText),
    Image(DesignImage),
    Rectangle(DesignShape),
    Circle(DesignShape),
    Line(DesignLine),
    Table(DesignTable),
    Spacer(DesignSpacer),
    QrCode(DesignCode),
    Barcode(DesignCode),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignText {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub style: DesignTextStyle,
    pub rotation: f32,
    pub hidden: bool,
    pub group_id: Option<String>,
    pub locked: bool,
    pub opacity: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignTextStyle {
    pub font: String,
    pub size: f32,
    pub color: String,
    pub align: String,
    pub vertical_align: String,
    pub opacity: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignImage {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub source: String,
    pub decorative: bool,
    pub rotation: f32,
    pub hidden: bool,
    pub opacity: Option<f32>,
    pub group_id: Option<String>,
    pub locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignShape {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub style: DesignShapeStyle,
    pub rotation: f32,
    pub hidden: bool,
    pub opacity: Option<f32>,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<f32>,
    pub group_id: Option<String>,
    pub locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignShapeStyle {
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<f32>,
    pub opacity: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignLine {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub style: DesignShapeStyle,
    pub rotation: f32,
    pub hidden: bool,
    pub opacity: Option<f32>,
    pub stroke: Option<String>,
    pub stroke_width: Option<f32>,
    pub group_id: Option<String>,
    pub locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignSpacer {
    pub height: f32,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignTable {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub columns: Vec<DesignColumn>,
    pub data: String,
    pub row_template: BTreeMap<String, String>,
    pub style: DesignTableStyle,
    pub rotation: f32,
    pub hidden: bool,
    pub opacity: Option<f32>,
    pub group_id: Option<String>,
    pub locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignColumn {
    pub header: String,
    pub width: f32,
    pub field: String,
    pub align: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignTableStyle {
    pub header_background: String,
    pub header_text_color: String,
    pub row_background: String,
    pub row_text_color: String,
    pub border_color: String,
    pub border_width: Option<f32>,
    pub alt_row_background: Option<String>,
    pub header_font: Option<String>,
    pub row_font: Option<String>,
    pub header_font_size: Option<f32>,
    pub row_font_size: Option<f32>,
    pub opacity: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DesignCode {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Payload text (QR/barcode). Template variables are filled in by the caller.
    pub value: Option<String>,
    pub text: Option<String>,
    pub data_field: Option<String>,
    /// EPC / SEPA / GiroCode flags from the old template JSON.
    pub epc: Option<serde_json::Value>,
    pub sepa: Option<serde_json::Value>,
    pub girocode: Option<serde_json::Value>,
    pub mode: Option<String>,
    pub barcode_type: Option<String>,
    pub rotation: f32,
    pub hidden: bool,
    pub opacity: Option<f32>,
    pub group_id: Option<String>,
    pub locked: bool,
}

impl Design {
    /// Parse the old template JSON. Unknown element types are skipped.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let value: serde_json::Value = serde_json::from_str(text)?;
        Ok(Self::from_value(&value))
    }

    /// Build a design from a JSON value. Unknown element types are skipped.
    pub fn from_value(value: &serde_json::Value) -> Self {
        let page = value.get("page").map(parse_page).unwrap_or_default();
        let mut elements = Vec::new();
        if let Some(list) = value.get("elements").and_then(|v| v.as_array()) {
            for raw in list {
                if let Some(el) = parse_element(raw) {
                    elements.push(el);
                }
            }
        }
        Self {
            page,
            elements,
            assets: Vec::new(),
        }
    }

    pub fn with_asset(mut self, name: impl Into<String>, image: ImageData) -> Self {
        self.assets.push(DesignAsset::new(name, image));
        self
    }
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A report PDF: title, meta, filters, tables with sums, bar chart, key/value forms,
/// paragraphs and signature blocks. Covers the old time-entry, mileage, per-diem,
/// summary, time-off and purchase-order PDFs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportDoc {
    pub title: String,
    pub subtitle: Option<String>,
    /// Company or document line above the title.
    pub heading: Option<String>,
    /// Left/right meta pairs printed under the title (old "Period:" / "Generated:").
    pub meta_left: Vec<String>,
    pub meta_right: Vec<String>,
    /// Active filters: label/value pairs or ready-made text (old "Filters: ...").
    pub filters: Vec<FilterItem>,
    pub sections: Vec<ReportSection>,
    pub landscape: bool,
    pub page_size: PageSize,
    /// Page margins in millimetres (default 15).
    pub margins_mm: Option<Margins>,
    /// Optional text in the footer ("Generated with Time Will Bill").
    pub footer_text: Option<String>,
    /// Show "Page x of y" (default true).
    pub page_numbers: bool,
    pub watermark: bool,
    /// Accent colour override.
    pub accent: Option<String>,
    /// RTL report direction.
    pub rtl: bool,
}

impl ReportDoc {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            page_numbers: true,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", untagged)]
pub enum FilterItem {
    Pair { label: String, value: String },
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportSection {
    Table(ReportTable),
    BarChart(ReportChart),
    KeyValues(ReportKeyValues),
    Text(ReportText),
    Signature(ReportSignature),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportColumn {
    pub header: String,
    pub align: Align,
    /// Relative column width; `None` = auto equal share.
    pub weight: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportRow {
    pub cells: Vec<String>,
    /// `normal`, `group` (date group heading, spans the table), `total` (subtotal row).
    pub kind: ReportRowKind,
}

impl Default for ReportRow {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            kind: ReportRowKind::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportRowKind {
    #[default]
    Normal,
    Group,
    Total,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportTable {
    pub title: Option<String>,
    pub columns: Vec<ReportColumn>,
    pub rows: Vec<ReportRow>,
    /// Sum row at the end: cells line up with columns (finished text).
    pub totals: Vec<String>,
    pub empty_text: Option<String>,
    /// Small print under the table.
    pub note: Option<String>,
    /// Highlight the totals row (default true when `totals` is not empty).
    pub highlight_totals: Option<bool>,
}

impl ReportTable {
    pub fn simple(headers: &[&str], rows: Vec<Vec<String>>) -> Self {
        Self {
            columns: headers
                .iter()
                .map(|h| ReportColumn {
                    header: (*h).into(),
                    align: Align::Left,
                    weight: None,
                })
                .collect(),
            rows: rows
                .into_iter()
                .map(|cells| ReportRow {
                    cells,
                    kind: ReportRowKind::Normal,
                })
                .collect(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportChart {
    pub title: Option<String>,
    pub bars: Vec<ReportBar>,
    /// Text printed when there are no bars.
    pub empty_text: Option<String>,
    /// Width of bars in percent of the widest value (0..=100). When `None`, the crate
    /// scales to the largest bar value.
    pub max_percent: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportBar {
    pub label: String,
    /// Finished value text printed at the end of the bar.
    pub value_text: String,
    /// Bar length number (any unit; 0..=max). Bar drawing only, never money math.
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportKeyValues {
    pub title: Option<String>,
    pub rows: Vec<(String, String)>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportText {
    pub title: Option<String>,
    /// Simple formatting (blank line = paragraph, **bold**, *italic*).
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportSignature {
    pub title: Option<String>,
    pub columns: Vec<SignatureColumn>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignatureColumn {
    pub title: String,
    /// Lines of text under the title (Name:, Date:, Signature:).
    pub lines: Vec<String>,
}

// ---------------------------------------------------------------------------
// Colour helpers
// ---------------------------------------------------------------------------

/// Normalise a CSS-style colour to `#rrggbb`. Named colours from the old template JSON
/// are accepted. Unknown values become `None`.
pub fn normalize_color(value: &str) -> Option<String> {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    let named = match lower.as_str() {
        "white" => Some("#ffffff"),
        "black" => Some("#000000"),
        "red" => Some("#ff0000"),
        "green" => Some("#008000"),
        "blue" => Some("#0000ff"),
        "yellow" => Some("#ffff00"),
        "cyan" => Some("#00ffff"),
        "magenta" => Some("#ff00ff"),
        "gray" | "grey" => Some("#808080"),
        "orange" => Some("#ffa500"),
        "purple" => Some("#800080"),
        "pink" => Some("#ffc0cb"),
        "brown" => Some("#a52a2a"),
        "silver" => Some("#c0c0c0"),
        "gold" => Some("#ffd700"),
        "navy" => Some("#000080"),
        "teal" => Some("#008080"),
        "transparent" | "none" => None,
        _ => None,
    };
    if named.is_some() {
        return named.map(str::to_string);
    }
    if let Some(hex) = v.strip_prefix('#') {
        match hex.len() {
            3 => {
                if hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    let mut out = String::from("#");
                    for ch in hex.chars() {
                        out.push(ch.to_ascii_lowercase());
                        out.push(ch.to_ascii_lowercase());
                    }
                    Some(out)
                } else {
                    None
                }
            }
            6 => {
                if hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    Some(format!("#{}", hex.to_ascii_lowercase()))
                } else {
                    None
                }
            }
            8 => {
                if hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    Some(format!("#{}", hex[..6].to_ascii_lowercase()))
                } else {
                    None
                }
            }
            _ => None,
        }
    } else if lower.starts_with("rgb(") && lower.ends_with(')') {
        let inner = &lower[4..lower.len() - 1];
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let mut out = String::from("#");
            for p in parts {
                let n: i64 = p.trim().parse().ok()?;
                if !(0..=255).contains(&n) {
                    return None;
                }
                out.push_str(&format!("{n:02x}"));
            }
            Some(out)
        } else {
            None
        }
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Manual parsers for the old template JSON (lenient about numeric strings)
// ---------------------------------------------------------------------------

/// Lenient number read from old JSON (number or numeric string).
pub(crate) fn f32_from_value(v: &serde_json::Value) -> Option<f32> {
    match v {
        serde_json::Value::Number(n) => n.as_f64().map(|f| f as f32),
        serde_json::Value::String(s) => s.trim().parse::<f32>().ok(),
        _ => None,
    }
}

fn parse_page(value: &serde_json::Value) -> DesignPage {
    let size = value
        .get("size")
        .and_then(|v| v.as_str())
        .unwrap_or("A4")
        .to_string();
    let margin = value.get("margin").map(|m| Margins {
        top: m.get("top").and_then(f32_from_value).unwrap_or(20.0),
        right: m.get("right").and_then(f32_from_value).unwrap_or(20.0),
        bottom: m.get("bottom").and_then(f32_from_value).unwrap_or(20.0),
        left: m.get("left").and_then(f32_from_value).unwrap_or(20.0),
    });
    DesignPage {
        size,
        margin: margin.unwrap_or_default(),
    }
}

fn get_f32(v: &serde_json::Value, key: &str) -> Option<f32> {
    v.get(key).and_then(f32_from_value)
}

fn get_str(v: &serde_json::Value, key: &str) -> Option<String> {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(serde_json::Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

fn get_bool(v: &serde_json::Value, key: &str) -> bool {
    match v.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        Some(serde_json::Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        _ => false,
    }
}

fn parse_style(v: &serde_json::Value) -> &serde_json::Value {
    static EMPTY: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    v.get("style")
        .unwrap_or_else(|| EMPTY.get_or_init(|| serde_json::json!({})))
}

fn base_text_fields(
    v: &serde_json::Value,
) -> (
    f32,
    f32,
    f32,
    f32,
    f32,
    bool,
    Option<f32>,
    Option<String>,
    bool,
) {
    (
        get_f32(v, "x").unwrap_or(0.0),
        get_f32(v, "y").unwrap_or(0.0),
        get_f32(v, "width").unwrap_or(0.0),
        get_f32(v, "height").unwrap_or(0.0),
        get_f32(v, "rotation").unwrap_or(0.0),
        get_bool(v, "hidden"),
        get_f32(v, "opacity"),
        get_str(v, "group_id").or_else(|| get_str(v, "groupId")),
        get_bool(v, "locked"),
    )
}

fn parse_text_style(v: &serde_json::Value) -> DesignTextStyle {
    let s = parse_style(v);
    let align = get_str(s, "align").unwrap_or_else(|| "left".into());
    let vertical_align = get_str(s, "verticalAlign")
        .or_else(|| get_str(s, "valign"))
        .unwrap_or_else(|| "top".into());
    DesignTextStyle {
        font: get_str(s, "font").unwrap_or_else(|| "Helvetica".into()),
        size: get_f32(s, "size").unwrap_or(10.0),
        color: get_str(s, "color").unwrap_or_else(|| "#000000".into()),
        align,
        vertical_align,
        opacity: get_f32(s, "opacity").unwrap_or(1.0),
    }
}

fn parse_shape_part(
    v: &serde_json::Value,
) -> (
    DesignShapeStyle,
    Option<String>,
    Option<String>,
    Option<f32>,
) {
    let s = parse_style(v);
    let style = DesignShapeStyle {
        fill: get_str(s, "fill").or_else(|| get_str(v, "fill")),
        stroke: get_str(s, "stroke").or_else(|| get_str(v, "stroke")),
        stroke_width: get_f32(s, "strokeWidth").or_else(|| get_f32(v, "strokeWidth")),
        opacity: get_f32(s, "opacity"),
    };
    let fill = get_str(v, "fill");
    let stroke = get_str(v, "stroke");
    let sw = get_f32(v, "strokeWidth");
    (style, fill, stroke, sw)
}

fn parse_element(v: &serde_json::Value) -> Option<Element> {
    let kind = v.get("type").and_then(|t| t.as_str())?.to_ascii_lowercase();
    let (x, y, width, height, rotation, hidden, opacity, group_id, locked) = base_text_fields(v);
    match kind.as_str() {
        "text" => {
            let style = parse_text_style(v);
            Some(Element::Text(DesignText {
                x,
                y,
                width: if width > 0.0 { width } else { 400.0 },
                height,
                text: get_str(v, "text").unwrap_or_default(),
                style,
                rotation,
                hidden,
                group_id,
                locked,
                opacity,
            }))
        }
        "image" => {
            let style = parse_style(v);
            Some(Element::Image(DesignImage {
                x,
                y,
                width: if width > 0.0 { width } else { 100.0 },
                height: if height > 0.0 { height } else { 100.0 },
                source: get_str(v, "source").unwrap_or_default(),
                decorative: get_bool(v, "decorative") || get_bool(style, "decorative"),
                rotation,
                hidden,
                opacity: opacity.or_else(|| get_f32(style, "opacity")),
                group_id,
                locked,
            }))
        }
        "rectangle" => {
            let (style, fill, stroke, sw) = parse_shape_part(v);
            Some(Element::Rectangle(DesignShape {
                x,
                y,
                width: if width > 0.0 { width } else { 100.0 },
                height: if height > 0.0 { height } else { 100.0 },
                style,
                rotation,
                hidden,
                opacity,
                fill,
                stroke,
                stroke_width: sw,
                group_id,
                locked,
            }))
        }
        "circle" => {
            let (style, fill, stroke, sw) = parse_shape_part(v);
            Some(Element::Circle(DesignShape {
                x,
                y,
                width: if width > 0.0 { width } else { 100.0 },
                height: if height > 0.0 { height } else { width },
                style,
                rotation,
                hidden,
                opacity,
                fill,
                stroke,
                stroke_width: sw,
                group_id,
                locked,
            }))
        }
        "line" => {
            let (style, _fill, stroke, sw) = parse_shape_part(v);
            Some(Element::Line(DesignLine {
                x,
                y,
                width: if width > 0.0 { width } else { 100.0 },
                style,
                rotation,
                hidden,
                opacity,
                stroke,
                stroke_width: sw,
                group_id,
                locked,
            }))
        }
        "spacer" => Some(Element::Spacer(DesignSpacer {
            height: get_f32(v, "height").unwrap_or(20.0),
            hidden,
        })),
        "table" => {
            let s = parse_style(v);
            let mut columns = Vec::new();
            if let Some(cols) = v.get("columns").and_then(|c| c.as_array()) {
                for c in cols {
                    columns.push(DesignColumn {
                        header: get_str(c, "header").unwrap_or_default(),
                        width: get_f32(c, "width").unwrap_or(100.0),
                        field: get_str(c, "field").unwrap_or_default(),
                        align: get_str(c, "align").unwrap_or_else(|| "left".into()),
                    });
                }
            }
            let mut row_template = BTreeMap::new();
            if let Some(rt) = v.get("row_template").and_then(|r| r.as_object()) {
                for (k, val) in rt {
                    if let Some(text) = val.as_str() {
                        row_template.insert(k.clone(), text.to_string());
                    }
                }
            }
            let header_background =
                get_str(s, "headerBackground").unwrap_or_else(|| "#f8f9fa".into());
            let header_text_color =
                get_str(s, "headerTextColor").unwrap_or_else(|| "#000000".into());
            let row_background = get_str(s, "rowBackground").unwrap_or_else(|| "#ffffff".into());
            let row_text_color = get_str(s, "rowTextColor").unwrap_or_else(|| "#000000".into());
            let alt_row_background =
                get_str(s, "altRowBackground").or_else(|| get_str(s, "alternateRowBackground"));
            let border_color = get_str(s, "borderColor").unwrap_or_else(|| "#e2e8f0".into());
            let style = DesignTableStyle {
                header_background,
                header_text_color,
                row_background,
                row_text_color,
                border_color,
                border_width: get_f32(s, "borderWidth"),
                alt_row_background,
                header_font: get_str(s, "headerFont"),
                row_font: get_str(s, "rowFont"),
                header_font_size: get_f32(s, "headerFontSize"),
                row_font_size: get_f32(s, "rowFontSize"),
                opacity: get_f32(s, "opacity"),
            };
            Some(Element::Table(DesignTable {
                x,
                y,
                width: if width > 0.0 { width } else { 515.0 },
                columns,
                data: get_str(v, "data").unwrap_or_default(),
                row_template,
                style,
                rotation,
                hidden,
                opacity,
                group_id,
                locked,
            }))
        }
        "qr_code" | "qr" => Some(Element::QrCode(parse_code(
            v, x, y, width, height, rotation, hidden, opacity, group_id, locked,
        ))),
        "barcode" => Some(Element::Barcode(parse_code(
            v, x, y, width, height, rotation, hidden, opacity, group_id, locked,
        ))),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_code(
    v: &serde_json::Value,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rotation: f32,
    hidden: bool,
    opacity: Option<f32>,
    group_id: Option<String>,
    locked: bool,
) -> DesignCode {
    DesignCode {
        x,
        y,
        width: if width > 0.0 { width } else { 80.0 },
        height: if height > 0.0 { height } else { 0.0 },
        value: get_str(v, "value"),
        text: get_str(v, "text"),
        data_field: get_str(v, "dataField").or_else(|| get_str(v, "data_field")),
        epc: v.get("epc").cloned(),
        sepa: v.get("sepa").cloned(),
        girocode: v.get("girocode").cloned(),
        mode: get_str(v, "mode"),
        barcode_type: get_str(v, "barcodeType").or_else(|| get_str(v, "barcode_type")),
        rotation,
        hidden,
        opacity,
        group_id,
        locked,
    }
}

impl DesignCode {
    /// True when the old EPC/SEPA/GiroCode flags are set.
    pub fn is_epc(&self) -> bool {
        let flags = [&self.epc, &self.sepa, &self.girocode];
        for flag in flags.into_iter().flatten() {
            match flag {
                serde_json::Value::Bool(true) => return true,
                serde_json::Value::String(s) => {
                    if matches!(
                        s.trim().to_ascii_lowercase().as_str(),
                        "epc" | "sepa" | "girocode" | "epc_sepa" | "true"
                    ) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        for flag in [&self.mode, &self.barcode_type, &self.data_field]
            .into_iter()
            .flatten()
        {
            if matches!(
                flag.trim().to_ascii_lowercase().as_str(),
                "epc" | "sepa" | "girocode" | "epc_sepa"
            ) {
                return true;
            }
        }
        false
    }
}

impl DesignTableStyle {
    pub fn resolved(&self) -> DesignTableStyle {
        DesignTableStyle {
            header_background: normalize_color(&self.header_background)
                .unwrap_or_else(|| "#f8f9fa".into()),
            header_text_color: normalize_color(&self.header_text_color)
                .unwrap_or_else(|| "#000000".into()),
            row_background: normalize_color(&self.row_background)
                .unwrap_or_else(|| "#ffffff".into()),
            row_text_color: normalize_color(&self.row_text_color)
                .unwrap_or_else(|| "#000000".into()),
            border_color: normalize_color(&self.border_color).unwrap_or_else(|| "#e2e8f0".into()),
            border_width: Some(self.border_width.unwrap_or(0.5).max(0.0)),
            alt_row_background: self.alt_row_background.as_deref().and_then(normalize_color),
            header_font: self.header_font.clone(),
            row_font: self.row_font.clone(),
            header_font_size: Some(self.header_font_size.unwrap_or(12.0).clamp(4.0, 72.0)),
            row_font_size: Some(self.row_font_size.unwrap_or(10.0).clamp(4.0, 72.0)),
            opacity: self.opacity,
        }
    }
}

impl DesignTextStyle {
    pub fn resolved(&self) -> DesignTextStyle {
        DesignTextStyle {
            font: self.font.clone(),
            size: self.size.clamp(4.0, 200.0),
            color: normalize_color(&self.color).unwrap_or_else(|| "#000000".into()),
            align: match self.align.to_ascii_lowercase().as_str() {
                "center" => "center".into(),
                "right" => "right".into(),
                "justify" => "justify".into(),
                _ => "left".into(),
            },
            vertical_align: match self.vertical_align.to_ascii_lowercase().as_str() {
                "middle" | "center" | "horizon" => "middle".into(),
                "bottom" => "bottom".into(),
                _ => "top".into(),
            },
            opacity: self.opacity.clamp(0.0, 1.0),
        }
    }
}

/// Dates of the old sample invoice, as ISO text and as finished text.
pub struct SampleDates<'a> {
    pub issue_iso: &'a str,
    pub issue_text: &'a str,
    pub due_iso: &'a str,
    pub due_text: &'a str,
    pub today_iso: &'a str,
}

/// The old sample invoice (24 hourly lines, 20 % tax) for previews when there is no bill.
pub fn sample_bill(
    seller: Party,
    buyer: Party,
    currency: &str,
    dates: &SampleDates<'_>,
) -> BillDoc {
    let lines: [(&str, &str, &str, &str); 3] = [
        (
            "Development\n\nFor period 01.12.2026-31.12.2026",
            "96",
            "70.00",
            "6720.00",
        ),
        ("Code review", "24.5", "45.00", "1102.50"),
        ("Project management", "8", "60.00", "480.00"),
    ];
    let mut doc = BillDoc::invoice("SAMPLE-0001", seller, buyer);
    doc.raw_number = Some("SAMPLE-0001".into());
    doc.issue_date = dates.issue_text.to_owned();
    doc.issue_date_iso = Some(dates.issue_iso.to_owned());
    doc.due_date = Some(dates.due_text.to_owned());
    doc.due_date_iso = Some(dates.due_iso.to_owned());
    doc.today_iso = Some(dates.today_iso.to_owned());
    doc.today = Some(dates.today_iso.to_owned());
    doc.currency = currency.to_owned();
    doc.status = Some(BillStatus::Draft);
    for _ in 0..8 {
        for (description, quantity, unit_price, amount) in lines {
            doc.lines.push(BillLine {
                description: description.to_owned(),
                quantity: Some(quantity.to_owned()),
                unit_price: Some(unit_price.to_owned()),
                amount: amount.to_owned(),
                kind: "time".into(),
                ..BillLine::default()
            });
        }
    }
    doc.subtotal = Some("66420.00".into());
    doc.tax_total = Some("13284.00".into());
    doc.taxes.push(TaxLine {
        rate: Some("20".into()),
        amount: "13284.00".into(),
        compound: false,
        taxable: None,
        label: None,
        kind: None,
    });
    doc.total = "79704.00".into();
    doc.outstanding = Some("79704.00".into());
    doc.notes = Some("Services under the agreement of 1 January 2026".into());
    doc.terms = Some("Payment within 30 days.".into());
    doc
}
