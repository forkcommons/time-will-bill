//! How the built-in bill layout looks: the office look settings and a saved template's look.

use twb_core::{Reader, Result};
use twb_pdf::{FontChoice, Look, LookPreset, PageSize};

use crate::store::LookConfig;

/// The old watermark line at the foot of exported PDFs (`pdf_credit_line`).
pub const CREDIT_LINE: &str = "Generated with Time Will Bill";

pub fn parse_preset(text: &str) -> Option<LookPreset> {
    match text.trim().to_ascii_lowercase().as_str() {
        "classic" => Some(LookPreset::Classic),
        "modern" => Some(LookPreset::Modern),
        "minimal" => Some(LookPreset::Minimal),
        "warm" => Some(LookPreset::Warm),
        _ => None,
    }
}

pub fn parse_font(text: &str) -> Option<FontChoice> {
    match text.trim().to_ascii_lowercase().as_str() {
        "sans" => Some(FontChoice::Sans),
        "serif" => Some(FontChoice::Serif),
        _ => None,
    }
}

fn apply(look: &mut Look, config: &LookConfig) {
    if let Some(preset) = config.preset.as_deref().and_then(parse_preset) {
        look.preset = preset;
    }
    if let Some(accent) = config
        .accent
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        look.accent = Some(accent.to_owned());
    }
    if let Some(font) = config.font.as_deref().and_then(parse_font) {
        look.font = Some(font);
    }
}

/// The office look from the `bill_design` settings page.
pub fn office_look(r: &Reader, page_size: &str) -> Result<Look> {
    let preset: String = r.setting("invoice_look_preset")?;
    let accent: String = r.setting("invoice_look_accent")?;
    let font: String = r.setting("invoice_look_font")?;
    let credit: bool = r.setting("pdf_credit_line")?;
    let mut look = Look {
        page_size: PageSize::from_name(page_size),
        footer_text: credit.then(|| CREDIT_LINE.to_owned()),
        ..Look::default()
    };
    apply(
        &mut look,
        &LookConfig {
            preset: Some(preset),
            accent: Some(accent),
            font: Some(font),
        },
    );
    Ok(look)
}

/// The office look with a saved template's look on top (when it has one).
pub fn look_for(r: &Reader, page_size: &str, config: Option<&LookConfig>) -> Result<Look> {
    let mut look = office_look(r, page_size)?;
    if let Some(config) = config {
        apply(&mut look, config);
    }
    Ok(look)
}

/// A look value sent by the screen, without saving it (for the preview).
pub fn look_from_config(r: &Reader, page_size: &str, config: &LookConfig) -> Result<Look> {
    look_for(r, page_size, Some(config))
}
