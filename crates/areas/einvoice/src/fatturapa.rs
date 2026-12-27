//! FatturaPA 1.2 XML export helpers (FPR12 B2B / FPA12 public administration).

use twb_core::{Dec4, Result};
use twb_taxes::words::natura_for_category;

use crate::model::{ClientInfo, ECreditNote, EInvoice, EItem, Office};
pub use crate::util::progressivo_from_id;
use crate::util::{price_rate_text, quantity_text, rate_text_currency, sha256_hex, take_chars};
use crate::xml::Xml;

pub const FATTURAPA_NS: &str = "http://ivaservizi.agenziaentrate.gov.it/docs/xsd/fatture/v1.2";
pub const FATTURAPA_VERSION_FPR: &str = "FPR12";
pub const FATTURAPA_VERSION_FPA: &str = "FPA12";

fn trim(value: &str) -> &str {
    value.trim()
}

fn clean(value: Option<&str>) -> &str {
    value.map(trim).unwrap_or("")
}

fn money(value: Dec4, decimals: u32) -> String {
    value.format(decimals).unwrap_or_else(|_| value.to_string())
}

/// Amount8DecimalType: a rate with the currency's decimals at least, at most four.
fn unit_price(value: Dec4, decimals: u32) -> String {
    price_rate_text(value, decimals)
}

fn qty(value: Dec4) -> String {
    quantity_text(value)
}

/// FPA12 for 6-character PA codes, otherwise FPR12 (B2B).
pub fn determine_formato(client: &ClientInfo) -> &'static str {
    let code = clean(client.sdi_codice_destinatario.as_deref()).to_uppercase();
    if code.chars().count() == 6 && code != "000000" && code != "XXXXXX" {
        FATTURAPA_VERSION_FPA
    } else {
        FATTURAPA_VERSION_FPR
    }
}

/// Return (CodiceDestinatario, PECDestinatario or None).
pub fn resolve_codice_destinatario(client: &ClientInfo) -> (String, Option<String>) {
    let code = clean(client.sdi_codice_destinatario.as_deref()).to_uppercase();
    let pec = clean(client.pec_email.as_deref()).to_owned();
    let country = clean(client.country.as_deref()).to_uppercase();
    let country = if country.is_empty() {
        "IT".to_owned()
    } else {
        country
    };
    if !code.is_empty() {
        if code == "0000000" {
            return (code, if pec.is_empty() { None } else { Some(pec) });
        }
        return (code, None);
    }
    if country != "IT" {
        return ("XXXXXXX".to_owned(), None);
    }
    if !pec.is_empty() {
        return ("0000000".to_owned(), Some(pec));
    }
    (String::new(), None)
}

/// Return FatturaPA Natura code for a given EN 16931 VAT category and rate.
pub fn resolve_natura_for_category(vat_category: &str, rate: Dec4) -> String {
    if rate > Dec4::ZERO {
        return String::new();
    }
    natura_for_category(vat_category).unwrap_or("").to_owned()
}

pub fn fatturapa_export_available() -> bool {
    true
}

fn vat_category(invoice: &EInvoice, office: &Office) -> String {
    let cat = clean(invoice.vat_category.as_deref());
    let cat = if cat.is_empty() {
        clean(Some(office.invoices_default_vat_category.as_str()))
    } else {
        cat
    };
    let cat = if cat.is_empty() { "S" } else { cat };
    cat.to_uppercase()
}

fn exemption_code(invoice: &EInvoice, office: &Office) -> String {
    let code = clean(invoice.vat_exemption_code.as_deref());
    if !code.is_empty() {
        code.to_owned()
    } else {
        clean(Some(office.invoices_default_vat_exemption_code.as_str())).to_owned()
    }
}

fn exemption_reason(invoice: &EInvoice, office: &Office) -> String {
    let reason = clean(invoice.vat_exemption_reason.as_deref());
    if !reason.is_empty() {
        reason.to_owned()
    } else {
        clean(Some(office.invoices_default_vat_exemption_reason.as_str())).to_owned()
    }
}

fn is_natura(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some('N') => {}
        _ => return false,
    }
    match chars.next() {
        Some(c) if c.is_ascii_digit() => {}
        _ => return false,
    }
    let rest = chars.as_str();
    if rest.is_empty() {
        return true;
    }
    matches!(rest.strip_prefix('.'),
        Some(frac) if !frac.is_empty() && frac.chars().all(|c| c.is_ascii_digit()))
}

/// Return the Natura code for 0% lines, else None.
pub fn resolve_natura(invoice: &EInvoice, office: &Office, tax_rate: Dec4) -> Option<String> {
    if tax_rate > Dec4::ZERO {
        return None;
    }
    let raw = exemption_code(invoice, office);
    if !raw.is_empty() && is_natura(&raw) {
        return Some(raw);
    }
    let cat = vat_category(invoice, office);
    if cat == "S" {
        return Some("N2.2".to_owned());
    }
    Some(natura_for_category(&cat).unwrap_or("N2.2").to_owned())
}

fn italian_id_parts(tax_id: &str, codice_fiscale: &str) -> (String, String, Option<String>) {
    let strip = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '.')
            .collect::<String>()
    };
    let vat = strip(tax_id);
    let cf = strip(codice_fiscale).to_uppercase();
    let mut country = "IT".to_owned();
    let mut digits = vat.clone();
    let first_two: String = vat.chars().take(2).collect();
    if vat.chars().count() >= 3 && first_two.chars().all(|c| c.is_alphabetic()) {
        country = first_two.to_uppercase();
        digits = vat.chars().skip(2).collect();
    }
    let mut id_codice = if digits.is_empty() {
        None
    } else {
        Some(digits)
    };
    let mut cf_out = if cf.is_empty() {
        None
    } else {
        Some(cf.clone())
    };
    if id_codice.is_none() && !cf.is_empty() {
        if cf.chars().count() == 11 && cf.chars().all(|c| c.is_ascii_digit()) {
            id_codice = Some(cf);
            cf_out = None;
        } else {
            id_codice = Some(cf);
        }
    }
    (country, id_codice.unwrap_or_default(), cf_out)
}

/// Human-readable messages for missing mandatory FatturaPA fields.
pub fn validate_fatturapa_ready(
    invoice: &EInvoice,
    office: &Office,
    client: Option<&ClientInfo>,
) -> Vec<String> {
    let mut issues = Vec::new();
    if clean(Some(office.company_name.as_str())).is_empty() {
        issues.push("Settings: company name is required (seller).".to_owned());
    }
    if clean(Some(office.company_street.as_str())).is_empty()
        && clean(Some(office.company_address.as_str())).is_empty()
    {
        issues.push("Settings: company street or address is required.".to_owned());
    }
    if clean(Some(office.company_postcode.as_str())).is_empty() {
        issues.push("Settings: company postcode (CAP) is required.".to_owned());
    }
    if clean(Some(office.company_city.as_str())).is_empty() {
        issues.push("Settings: company city is required.".to_owned());
    }
    let country = clean(Some(office.company_country.as_str())).to_uppercase();
    if country.is_empty() {
        issues.push("Settings: company country (ISO 2) is required.".to_owned());
    } else if country == "IT" && clean(Some(office.company_provincia.as_str())).is_empty() {
        issues.push(
            "Settings: company provincia (2 letters) is required for Italian sellers.".to_owned(),
        );
    }
    if clean(Some(office.company_regime_fiscale.as_str())).is_empty() {
        issues.push("Settings: RegimeFiscale is required (e.g. RF01).".to_owned());
    }
    let tax_id = clean(Some(office.company_tax_id.as_str()));
    let cf = clean(Some(office.company_codice_fiscale.as_str()));
    if tax_id.is_empty() && cf.is_empty() {
        issues.push(
            "Settings: company VAT ID (Partita IVA) or Codice Fiscale is required.".to_owned(),
        );
    }
    match client {
        None => issues.push("Invoice must be linked to a client.".to_owned()),
        Some(client) => {
            if clean(Some(client.name.as_str())).is_empty() {
                issues.push("Client: name is required.".to_owned());
            }
            if clean(client.street.as_deref()).is_empty()
                && clean(client.address.as_deref()).is_empty()
            {
                issues.push("Client: street or address is required.".to_owned());
            }
            if clean(client.postcode.as_deref()).is_empty() {
                issues.push("Client: postcode (CAP) is required.".to_owned());
            }
            if clean(client.city.as_deref()).is_empty() {
                issues.push("Client: city is required.".to_owned());
            }
            let c_country = clean(client.country.as_deref()).to_uppercase();
            if c_country.is_empty() {
                issues.push("Client: country (ISO 2) is required.".to_owned());
            } else if c_country == "IT" && clean(client.provincia.as_deref()).is_empty() {
                issues.push(
                    "Client: provincia (2 letters) is required for Italian buyers.".to_owned(),
                );
            }
            let mut c_vat = clean(client.vat_id.as_deref()).to_owned();
            if c_vat.is_empty() {
                c_vat = client.custom("vat_id");
                if c_vat.trim().is_empty() {
                    c_vat = client.custom("tax_id");
                }
            }
            let c_cf = clean(client.codice_fiscale.as_deref());
            if c_vat.trim().is_empty() && c_cf.is_empty() {
                issues
                    .push("Client: VAT ID (Partita IVA) or Codice Fiscale is required.".to_owned());
            }
            let (code, pec) = resolve_codice_destinatario(client);
            if code.is_empty() {
                issues.push("Client: SDI Codice Destinatario or PEC email is required.".to_owned());
            }
            let formato = determine_formato(client);
            if formato == FATTURAPA_VERSION_FPA && code.chars().count() != 6 {
                issues.push("Client: public administration invoices require a 6-character Codice Destinatario.".to_owned());
            }
            if code == "0000000" && pec.is_none() {
                issues.push(
                    "Client: PEC email is required when Codice Destinatario is 0000000.".to_owned(),
                );
            }
        }
    }
    if clean(Some(invoice.number.as_str())).is_empty() {
        issues.push("Invoice number is required.".to_owned());
    }
    issues
}

fn add_id_fiscale_iva(x: &mut Xml, paese: &str, codice: &str) {
    x.open("IdFiscaleIVA", &[]);
    x.leaf("IdPaese", paese, &[]);
    x.leaf("IdCodice", codice, &[]);
    x.close("IdFiscaleIVA");
}

fn add_address(
    x: &mut Xml,
    street: &str,
    postcode: &str,
    city: &str,
    provincia: &str,
    country: &str,
) {
    x.open("Sede", &[]);
    let street = if street.trim().is_empty() {
        "N/A"
    } else {
        street.trim()
    };
    x.leaf("Indirizzo", &take_chars(street, 60), &[]);
    let nation = {
        let c = country.trim().to_uppercase();
        if c.is_empty() {
            "IT".to_owned()
        } else {
            take_chars(&c, 2)
        }
    };
    let cap = if nation != "IT" {
        "00000".to_owned()
    } else {
        let digits: String = postcode.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            "00000".to_owned()
        } else {
            let five: String = digits.chars().take(5).collect();
            format!("{five:0>5}")
        }
    };
    x.leaf("CAP", &cap, &[]);
    let city = if city.trim().is_empty() {
        "N/A"
    } else {
        city.trim()
    };
    x.leaf("Comune", &take_chars(city, 60), &[]);
    if nation == "IT" && !provincia.trim().is_empty() {
        x.leaf(
            "Provincia",
            &take_chars(&provincia.trim().to_uppercase(), 2),
            &[],
        );
    }
    x.leaf("Nazione", &nation, &[]);
    x.close("Sede");
}

fn transmitter_id(office: &Office) -> String {
    let strip = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '.')
            .collect::<String>()
    };
    let tid = office.sdi_transmitter_id.trim();
    if !tid.is_empty() {
        let first_two: String = tid.chars().take(2).collect();
        if tid.chars().count() > 2 && first_two.chars().all(|c| c.is_alphabetic()) {
            return strip(&tid.chars().skip(2).collect::<String>());
        }
        return strip(tid);
    }
    let cf = office.company_codice_fiscale.trim();
    if !cf.is_empty() {
        return strip(cf);
    }
    let tax = office.company_tax_id.trim();
    if !tax.is_empty() {
        let first_two: String = tax.chars().take(2).collect();
        if tax.chars().count() >= 3 && first_two.chars().all(|c| c.is_alphabetic()) {
            return strip(&tax.chars().skip(2).collect::<String>());
        }
        return strip(tax);
    }
    "00000000000".to_owned()
}

pub fn build_fatturapa_filename(transmitter_id: &str, progressivo: &str) -> String {
    let tid: String = transmitter_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let prog: String = if progressivo.trim().is_empty() {
        "00001".to_owned()
    } else {
        progressivo.trim().chars().take(10).collect()
    };
    format!("IT{tid}_{prog}.xml")
}

fn refused_lines(invoice: &EInvoice) -> Vec<EItem> {
    let mut lines: Vec<EItem> = invoice.items.clone();
    lines.extend(invoice.others.iter().cloned());
    if lines.is_empty() {
        let amount = if invoice.subtotal.is_zero() {
            invoice.total_amount
        } else {
            invoice.subtotal
        };
        let description = clean(invoice.notes.as_deref());
        lines.push(EItem {
            description: if description.is_empty() {
                "Services".to_owned()
            } else {
                description.to_owned()
            },
            quantity: Dec4::from_int(1).unwrap_or(Dec4::ZERO),
            unit_price: amount,
            line_total: amount,
            ..EItem::default()
        });
    }
    lines
}

/// Build FatturaPA 1.2 XML. Returns `(xml_string, filename, sha256_hex)`.
pub fn build_fatturapa_xml(
    invoice: &EInvoice,
    office: &Office,
    client: &ClientInfo,
    progressivo: &str,
) -> Result<(String, String, String)> {
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let currency_code = {
        let c = invoice.currency_code.trim().to_uppercase();
        if c.is_empty() {
            "EUR".to_owned()
        } else {
            take_chars(&c, 3)
        }
    };
    let decimals = twb_core::currency_decimals(&currency_code);
    let formato = determine_formato(client);
    let (codice_dest, pec_dest) = resolve_codice_destinatario(client);
    let transmitter = transmitter_id(office);
    let progressivo = if progressivo.trim().is_empty() {
        progressivo_from_id(invoice.id.max(1))
    } else {
        take_chars(progressivo.trim(), 10)
    };
    let tax_rate = invoice.tax_rate;
    let natura = resolve_natura(invoice, office, tax_rate);
    let rif_norm = if natura.is_some() {
        exemption_reason(invoice, office)
    } else {
        String::new()
    };

    let mut x = Xml::new();
    x.open(
        "p:FatturaElettronica",
        &[("xmlns:p", FATTURAPA_NS), ("versione", formato)],
    );
    x.open("FatturaElettronicaHeader", &[]);

    // DatiTrasmissione
    x.open("DatiTrasmissione", &[]);
    x.open("IdTrasmittente", &[]);
    x.leaf("IdPaese", "IT", &[]);
    x.leaf("IdCodice", &transmitter, &[]);
    x.close("IdTrasmittente");
    x.leaf("ProgressivoInvio", &progressivo, &[]);
    x.leaf("FormatoTrasmissione", formato, &[]);
    let dest_code = if codice_dest.is_empty() {
        "0000000"
    } else {
        &codice_dest
    };
    x.leaf("CodiceDestinatario", dest_code, &[]);
    if let Some(pec) = pec_dest.as_deref().filter(|_| dest_code == "0000000") {
        x.leaf("PECDestinatario", pec, &[]);
    }
    x.close("DatiTrasmissione");

    // CedentePrestatore
    let seller_vat = office.company_tax_id.trim();
    let seller_cf = office.company_codice_fiscale.trim();
    let (s_paese, s_codice, s_cf) = italian_id_parts(seller_vat, seller_cf);
    x.open("CedentePrestatore", &[]);
    x.open("DatiAnagrafici", &[]);
    if !s_codice.is_empty() {
        add_id_fiscale_iva(&mut x, &s_paese, &s_codice);
    }
    if let Some(cf) = s_cf.as_deref() {
        x.leaf("CodiceFiscale", cf, &[]);
    }
    x.open("Anagrafica", &[]);
    let seller_name = clean(Some(office.company_name.as_str()));
    let seller_name = if seller_name.is_empty() {
        "Company"
    } else {
        seller_name
    };
    x.leaf("Denominazione", &take_chars(seller_name, 80), &[]);
    x.close("Anagrafica");
    let regime = clean(Some(office.company_regime_fiscale.as_str()));
    x.leaf(
        "RegimeFiscale",
        if regime.is_empty() { "RF01" } else { regime },
        &[],
    );
    x.close("DatiAnagrafici");
    let seller_street = {
        let s = office.company_street.trim();
        if s.is_empty() {
            office.company_address.trim()
        } else {
            s
        }
    };
    add_address(
        &mut x,
        seller_street,
        office.company_postcode.trim(),
        office.company_city.trim(),
        office.company_provincia.trim(),
        {
            let c = office.company_country.trim();
            if c.is_empty() { "IT" } else { c }
        },
    );
    x.close("CedentePrestatore");

    // CessionarioCommittente
    let mut buyer_vat = client
        .vat_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    if buyer_vat.is_empty() {
        buyer_vat = client.custom("vat_id").trim().to_owned();
        if buyer_vat.is_empty() {
            buyer_vat = client.custom("tax_id").trim().to_owned();
        }
    }
    let buyer_cf = client
        .codice_fiscale
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let (mut b_paese, b_codice, b_cf) = italian_id_parts(&buyer_vat, buyer_cf);
    let buyer_country = {
        let c = client
            .country
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_uppercase();
        if c.is_empty() {
            if b_paese.is_empty() {
                "IT".to_owned()
            } else {
                b_paese.clone()
            }
        } else {
            c
        }
    };
    if buyer_country != "IT" && b_paese.is_empty() {
        b_paese = buyer_country.clone();
    }
    x.open("CessionarioCommittente", &[]);
    x.open("DatiAnagrafici", &[]);
    if !b_codice.is_empty() {
        let paese = if b_paese.is_empty() {
            &buyer_country
        } else {
            &b_paese
        };
        add_id_fiscale_iva(&mut x, paese, &b_codice);
    }
    if let Some(cf) = b_cf.as_deref() {
        x.leaf("CodiceFiscale", cf, &[]);
    }
    x.open("Anagrafica", &[]);
    let buyer_name = {
        let name = client.name.trim();
        let name = if name.is_empty() {
            invoice.client_name.trim()
        } else {
            name
        };
        if name.is_empty() { "Customer" } else { name }
    };
    x.leaf("Denominazione", &take_chars(buyer_name, 80), &[]);
    x.close("Anagrafica");
    x.close("DatiAnagrafici");
    let buyer_street = {
        let s = client.street.as_deref().map(str::trim).unwrap_or("");
        if s.is_empty() {
            client.address.as_deref().map(str::trim).unwrap_or("")
        } else {
            s
        }
    };
    add_address(
        &mut x,
        buyer_street,
        client.postcode.as_deref().unwrap_or("").trim(),
        client.city.as_deref().unwrap_or("").trim(),
        client.provincia.as_deref().unwrap_or("").trim(),
        &buyer_country,
    );
    x.close("CessionarioCommittente");
    x.close("FatturaElettronicaHeader");

    // Body
    x.open("FatturaElettronicaBody", &[]);
    x.open("DatiGenerali", &[]);
    x.open("DatiGeneraliDocumento", &[]);
    x.leaf("TipoDocumento", "TD01", &[]);
    x.leaf("Divisa", &currency_code, &[]);
    x.leaf(
        "Data",
        &invoice
            .issue_date
            .map(|d| d.to_string())
            .unwrap_or_default(),
        &[],
    );
    x.leaf("Numero", &take_chars(invoice.number.trim(), 20), &[]);
    x.leaf(
        "ImportoTotaleDocumento",
        &money(invoice.total_amount, decimals),
        &[],
    );
    x.close("DatiGeneraliDocumento");
    let cig = clean(invoice.cig.as_deref());
    let cup = clean(invoice.cup.as_deref());
    if !cig.is_empty() || !cup.is_empty() {
        x.open("DatiOrdineAcquisto", &[]);
        let number = invoice.number.trim();
        let id_text = if number.is_empty() {
            "1".to_owned()
        } else {
            take_chars(number, 20)
        };
        x.leaf("IdDocumento", &id_text, &[]);
        if !cig.is_empty() {
            x.leaf("CodiceCIG", &take_chars(cig, 15), &[]);
        }
        if !cup.is_empty() {
            x.leaf("CodiceCUP", &take_chars(cup, 15), &[]);
        }
        x.close("DatiOrdineAcquisto");
    }
    x.close("DatiGenerali");

    // Lines
    x.open("DatiBeniServizi", &[]);
    let lines = refused_lines(invoice);
    for (idx, line) in lines.iter().enumerate() {
        x.open("DettaglioLinee", &[]);
        x.leaf("NumeroLinea", &(idx + 1).to_string(), &[]);
        x.leaf("Descrizione", &take_chars(&line.description, 1000), &[]);
        x.leaf("Quantita", &qty(line.quantity), &[]);
        x.leaf(
            "PrezzoUnitario",
            &unit_price(line.unit_price, decimals),
            &[],
        );
        if !line.discount_percent.is_zero() || !line.discount_amount.is_zero() {
            x.open("ScontoMaggiorazione", &[]);
            x.leaf("Tipo", "SC", &[]);
            if !line.discount_percent.is_zero() {
                x.leaf(
                    "Percentuale",
                    &twb_core::rate_text(line.discount_percent, 2),
                    &[],
                );
            }
            if !line.discount_amount.is_zero() {
                x.leaf("Importo", &money(line.discount_amount, decimals), &[]);
            }
            x.close("ScontoMaggiorazione");
        }
        x.leaf("PrezzoTotale", &money(line.line_total, decimals), &[]);
        let line_tax_rate = match line.tax_rate {
            Some(rate) if !rate.is_zero() => rate,
            _ => tax_rate,
        };
        x.leaf(
            "AliquotaIVA",
            &rate_text_currency(line_tax_rate, decimals),
            &[],
        );
        if let Some(natura) = natura.as_deref() {
            x.leaf("Natura", natura, &[]);
        }
        x.close("DettaglioLinee");
    }
    if !invoice.tax_groups.is_empty() {
        for grp in &invoice.tax_groups {
            let grp_rate = grp.rate;
            let grp_cat = if grp.category.trim().is_empty() {
                if grp_rate > Dec4::ZERO { "S" } else { "O" }.to_owned()
            } else {
                grp.category.trim().to_uppercase()
            };
            let grp_natura = if grp_cat == "S" {
                String::new()
            } else {
                resolve_natura_for_category(&grp_cat, grp_rate)
            };
            x.open("DatiRiepilogo", &[]);
            x.leaf("AliquotaIVA", &rate_text_currency(grp_rate, decimals), &[]);
            if !grp_natura.is_empty() {
                x.leaf("Natura", &grp_natura, &[]);
            }
            x.leaf("ImponibileImporto", &money(grp.taxable, decimals), &[]);
            x.leaf("Imposta", &money(grp.tax, decimals), &[]);
            x.leaf("EsigibilitaIVA", "I", &[]);
            if !rif_norm.is_empty() && !grp_natura.is_empty() {
                x.leaf("RiferimentoNormativo", &take_chars(&rif_norm, 100), &[]);
            }
            x.close("DatiRiepilogo");
        }
    } else {
        let inv_sub = invoice.subtotal;
        let inv_tax = invoice.tax_amount;
        x.open("DatiRiepilogo", &[]);
        x.leaf("AliquotaIVA", &rate_text_currency(tax_rate, decimals), &[]);
        if let Some(natura) = natura.as_deref() {
            x.leaf("Natura", natura, &[]);
        }
        x.leaf("ImponibileImporto", &money(inv_sub, decimals), &[]);
        x.leaf("Imposta", &money(inv_tax, decimals), &[]);
        x.leaf("EsigibilitaIVA", "I", &[]);
        if !rif_norm.is_empty() {
            x.leaf("RiferimentoNormativo", &take_chars(&rif_norm, 100), &[]);
        }
        x.close("DatiRiepilogo");
    }
    x.close("DatiBeniServizi");

    // Payment
    let iban = office.company_iban.trim();
    if !iban.is_empty() || invoice.due_date.is_some() {
        x.open("DatiPagamento", &[]);
        x.leaf("CondizioniPagamento", "TP02", &[]);
        x.open("DettaglioPagamento", &[]);
        x.leaf("ModalitaPagamento", "MP05", &[]);
        if let Some(due) = invoice.due_date {
            x.leaf("DataScadenzaPagamento", &due.to_string(), &[]);
        }
        x.leaf(
            "ImportoPagamento",
            &money(invoice.total_amount, decimals),
            &[],
        );
        if !iban.is_empty() {
            x.leaf("IBAN", &iban.replace(' ', ""), &[]);
        }
        x.close("DettaglioPagamento");
        x.close("DatiPagamento");
    }
    x.close("FatturaElettronicaBody");
    x.close("p:FatturaElettronica");

    let xml = x.finish();
    let filename = build_fatturapa_filename(&transmitter, &progressivo);
    let sha = sha256_hex(&xml);
    Ok((xml, filename, sha))
}

/// Build a FatturaPA XML credit note (TipoDocumento TD04) with DatiFattureCollegate.
/// Returns `(xml_bytes, filename)`.
pub fn build_fatturapa_credit_note_xml(
    credit: &ECreditNote,
    invoice: &EInvoice,
    office: &Office,
    client: &ClientInfo,
) -> Result<(Vec<u8>, String)> {
    twb_taxes::words::refuse_second_tax(credit.tax2_rate, credit.tax2_amount)?;
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let tax_rate = credit.tax_rate;
    let subtotal = credit.subtotal;
    let tax_amount = credit.tax_amount;
    let category = credit
        .vat_category
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if tax_rate > Dec4::ZERO {
                "S".to_owned()
            } else {
                "Z".to_owned()
            }
        });
    let shim = EInvoice {
        id: credit.id,
        number: credit.number.clone(),
        issue_date: credit.issue_date.or(invoice.issue_date),
        due_date: None,
        currency_code: if credit.currency_code.trim().is_empty() {
            invoice.currency_code.clone()
        } else {
            credit.currency_code.clone()
        },
        subtotal,
        tax_rate,
        tax_amount,
        tax2_rate: credit.tax2_rate,
        tax2_amount: credit.tax2_amount,
        total_amount: credit.total_amount,
        amount_paid: Dec4::ZERO,
        notes: credit.notes.clone(),
        terms: None,
        buyer_reference: invoice.buyer_reference.clone(),
        payment_terms: None,
        vat_category: credit
            .vat_category
            .clone()
            .or_else(|| invoice.vat_category.clone()),
        vat_exemption_reason: invoice.vat_exemption_reason.clone(),
        vat_exemption_code: invoice.vat_exemption_code.clone(),
        cig: invoice.cig.clone(),
        cup: invoice.cup.clone(),
        project_name: invoice.project_name.clone(),
        client_id: invoice.client_id,
        client_name: invoice.client_name.clone(),
        client_email: invoice.client_email.clone(),
        client_address: invoice.client_address.clone(),
        items: credit
            .items
            .iter()
            .map(|item| EItem {
                description: item.description.clone(),
                quantity: item.quantity,
                unit_price: item.unit_price,
                line_total: item.line_total,
                tax_rate: item.tax_rate.or(Some(tax_rate)),
                vat_category: item.vat_category.clone().or_else(|| Some(category.clone())),
                discount_percent: item.discount_percent,
                discount_amount: item.discount_amount,
                ..EItem::default()
            })
            .collect(),
        others: Vec::new(),
        tax_groups: vec![crate::model::TaxGroup {
            category,
            rate: tax_rate,
            taxable: subtotal,
            tax: tax_amount,
        }],
    };
    let progressivo = progressivo_from_id(credit.id.max(1));
    let (xml, filename, _sha) = build_fatturapa_xml(&shim, office, client, &progressivo)?;
    // Patch TipoDocumento TD01 -> TD04 and inject DatiFattureCollegate.
    let linked_id = if invoice.number.trim().is_empty() {
        "1".to_owned()
    } else {
        take_chars(invoice.number.trim(), 20)
    };
    let mut linked = format!(
        "<DatiFattureCollegate><IdDocumento>{}</IdDocumento>",
        escape_text(&linked_id)
    );
    if let Some(issue) = invoice.issue_date {
        linked.push_str(&format!("<Data>{issue}</Data>"));
    }
    linked.push_str("</DatiFattureCollegate>");
    let mut out = xml.replacen(
        "<TipoDocumento>TD01</TipoDocumento>",
        "<TipoDocumento>TD04</TipoDocumento>",
        1,
    );
    if let Some(pos) = out.find("</DatiGeneraliDocumento>") {
        let at = pos + "</DatiGeneraliDocumento>".len();
        out.insert_str(at, &linked);
    } else if let Some(pos) = out.find("</DatiGenerali>") {
        out.insert_str(pos, &linked);
    }
    Ok((out.into_bytes(), filename))
}

fn escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
