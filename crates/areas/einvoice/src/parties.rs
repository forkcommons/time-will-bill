//! Parties of electronic invoices, built from the office settings and the client.

use crate::model::{ClientInfo, EInvoice, Office, Party};
use crate::ubl::{PaymentMeans, UblOptions};

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn clean_owned(value: &str) -> Option<String> {
    clean(Some(value))
}

fn client_tax_id(client: &ClientInfo) -> Option<String> {
    clean(client.vat_id.as_deref())
        .or_else(|| clean_owned(&client.custom("vat_id")))
        .or_else(|| clean_owned(&client.custom("tax_id")))
}

fn client_country(client: &ClientInfo) -> Option<String> {
    clean(client.country.as_deref())
        .or_else(|| clean_owned(&client.custom("peppol_country")))
        .or_else(|| clean_owned(&client.custom("country")))
        .or_else(|| clean_owned(&client.custom("country_code")))
}

fn office_country(office: &Office) -> Option<String> {
    clean_owned(&office.company_country).or_else(|| clean_owned(&office.peppol_sender_country))
}

/// The sender of a Peppol send. Fails with a message for people when the endpoint is missing.
pub fn peppol_sender(office: &Office) -> Result<Party, String> {
    let endpoint_id = clean_owned(&office.peppol_sender_endpoint_id);
    let scheme_id = clean_owned(&office.peppol_sender_scheme_id);
    let (Some(endpoint_id), Some(endpoint_scheme_id)) = (endpoint_id, scheme_id) else {
        return Err("Missing PEPPOL_SENDER_ENDPOINT_ID / PEPPOL_SENDER_SCHEME_ID".to_owned());
    };
    let street = clean_owned(&office.company_street);
    let address_line = clean_owned(&office.company_address).or_else(|| street.clone());
    Ok(Party {
        endpoint_id,
        endpoint_scheme_id,
        name: clean_owned(&office.company_name).unwrap_or_else(|| "Company".to_owned()),
        tax_id: clean_owned(&office.company_tax_id),
        address_line,
        street,
        city: clean_owned(&office.company_city),
        postcode: clean_owned(&office.company_postcode),
        country_code: clean_owned(&office.peppol_sender_country)
            .or_else(|| clean_owned(&office.company_country)),
        email: clean_owned(&office.company_email),
        phone: clean_owned(&office.company_phone),
        ..Party::default()
    })
}

/// The recipient of a Peppol send, with its endpoint and scheme.
pub fn peppol_recipient(
    invoice: &EInvoice,
    client: &ClientInfo,
) -> Result<(Party, String, String), String> {
    let endpoint_id = client.custom("peppol_endpoint_id").trim().to_owned();
    let scheme_id = client.custom("peppol_scheme_id").trim().to_owned();
    if endpoint_id.is_empty() || scheme_id.is_empty() {
        return Err(
            "Client is missing Peppol endpoint details (custom_fields.peppol_endpoint_id / peppol_scheme_id)"
                .to_owned(),
        );
    }
    let name = clean_owned(&client.name)
        .or_else(|| clean_owned(&invoice.client_name))
        .unwrap_or_else(|| "Customer".to_owned());
    let street = clean(client.street.as_deref());
    let party = Party {
        endpoint_id: endpoint_id.clone(),
        endpoint_scheme_id: scheme_id.clone(),
        name,
        tax_id: client_tax_id(client),
        address_line: clean(client.address.as_deref())
            .or_else(|| clean(invoice.client_address.as_deref()))
            .or_else(|| street.clone()),
        street,
        city: clean(client.city.as_deref()),
        postcode: clean(client.postcode.as_deref()),
        country_code: clean_owned(&client.custom("peppol_country"))
            .or_else(|| clean(client.country.as_deref())),
        email: clean(client.email.as_deref()).or_else(|| clean(invoice.client_email.as_deref())),
        phone: clean(client.phone.as_deref()),
        ..Party::default()
    };
    Ok((party, endpoint_id, scheme_id))
}

/// The seller party for XRechnung.
pub fn xrechnung_supplier(office: &Office) -> Party {
    let tax_id = clean_owned(&office.company_tax_id);
    let mut endpoint_id = clean_owned(&office.peppol_sender_endpoint_id);
    let mut scheme_id = clean_owned(&office.peppol_sender_scheme_id);
    if endpoint_id.is_none()
        && let Some(tax) = &tax_id
    {
        endpoint_id = Some(tax.replace(' ', ""));
        scheme_id = Some("9930".to_owned());
    }
    let endpoint_id =
        endpoint_id.unwrap_or_else(|| tax_id.clone().unwrap_or_else(|| "SELLER".to_owned()));
    let scheme_id = scheme_id.unwrap_or_else(|| "9930".to_owned());
    let country =
        clean_owned(&office.company_country).or_else(|| clean_owned(&office.peppol_sender_country));
    let street = clean_owned(&office.company_street);
    let address_line = street
        .clone()
        .or_else(|| clean_owned(&office.company_address));
    Party {
        endpoint_id,
        endpoint_scheme_id: scheme_id,
        name: clean_owned(&office.company_name).unwrap_or_else(|| "Company".to_owned()),
        tax_id,
        address_line,
        street,
        city: clean_owned(&office.company_city),
        postcode: clean_owned(&office.company_postcode),
        country_code: country,
        email: clean_owned(&office.company_email),
        phone: clean_owned(&office.company_phone),
        ..Party::default()
    }
}

/// The customer party for XRechnung (routed by the Leitweg-ID).
pub fn xrechnung_customer(invoice: &EInvoice, client: &ClientInfo, leitweg_id: &str) -> Party {
    let street = clean(client.street.as_deref());
    let address_line = street.clone().or_else(|| clean(client.address.as_deref()));
    Party {
        endpoint_id: leitweg_id.to_owned(),
        endpoint_scheme_id: "0204".to_owned(),
        name: clean_owned(&client.name)
            .or_else(|| clean_owned(&invoice.client_name))
            .unwrap_or_else(|| "Customer".to_owned()),
        tax_id: client_tax_id(client),
        address_line,
        street,
        city: clean(client.city.as_deref()),
        postcode: clean(client.postcode.as_deref()),
        country_code: client_country(client),
        email: clean(client.email.as_deref()).or_else(|| clean(invoice.client_email.as_deref())),
        phone: clean(client.phone.as_deref()),
        ..Party::default()
    }
}

/// The seller of a Factur-X / ZUGFeRD bill.
pub fn cii_seller(office: &Office) -> Party {
    let street = clean_owned(&office.company_street);
    let address_line = street
        .clone()
        .or_else(|| clean_owned(&office.company_address));
    Party {
        name: clean_owned(&office.company_name).unwrap_or_else(|| "Company".to_owned()),
        tax_id: clean_owned(&office.company_tax_id),
        address_line,
        street,
        city: clean_owned(&office.company_city),
        postcode: clean_owned(&office.company_postcode),
        country_code: office_country(office),
        email: clean_owned(&office.company_email),
        phone: clean_owned(&office.company_phone),
        endpoint_id: clean_owned(&office.peppol_sender_endpoint_id).unwrap_or_default(),
        endpoint_scheme_id: clean_owned(&office.peppol_sender_scheme_id).unwrap_or_default(),
        iban: clean_owned(&office.company_iban),
        bic: clean_owned(&office.company_bic),
    }
}

/// The buyer of a Factur-X / ZUGFeRD bill.
pub fn cii_buyer(invoice: &EInvoice, client: Option<&ClientInfo>) -> Party {
    match client {
        Some(client) => {
            let street = clean(client.street.as_deref());
            let address_line = street
                .clone()
                .or_else(|| clean(client.address.as_deref()))
                .or_else(|| clean(invoice.client_address.as_deref()));
            Party {
                name: clean_owned(&client.name)
                    .or_else(|| clean_owned(&invoice.client_name))
                    .unwrap_or_else(|| "Customer".to_owned()),
                tax_id: client_tax_id(client),
                address_line,
                street,
                city: clean(client.city.as_deref()),
                postcode: clean(client.postcode.as_deref()),
                country_code: client_country(client),
                email: clean(client.email.as_deref())
                    .or_else(|| clean(invoice.client_email.as_deref())),
                phone: clean(client.phone.as_deref()),
                endpoint_id: clean_owned(&client.custom("peppol_endpoint_id")).unwrap_or_default(),
                endpoint_scheme_id: clean_owned(&client.custom("peppol_scheme_id"))
                    .unwrap_or_default(),
                ..Party::default()
            }
        }
        None => Party {
            name: clean_owned(&invoice.client_name).unwrap_or_else(|| "Customer".to_owned()),
            address_line: clean(invoice.client_address.as_deref()),
            email: clean(invoice.client_email.as_deref()),
            ..Party::default()
        },
    }
}

/// The UBL options for an ordinary Peppol invoice: seller contact and payment instructions when known.
pub fn peppol_invoice_options(office: &Office, invoice_number: &str) -> UblOptions {
    let iban = office.company_iban.trim();
    let payment_means = if iban.is_empty() {
        None
    } else {
        Some(PaymentMeans {
            iban: iban.to_owned(),
            bic: {
                let bic = office.company_bic.trim();
                if bic.is_empty() {
                    None
                } else {
                    Some(bic.to_owned())
                }
            },
            payment_id: {
                let n = invoice_number.trim();
                if n.is_empty() {
                    None
                } else {
                    Some(n.to_owned())
                }
            },
        })
    };
    let supplier_contact_name = {
        let name = office.company_name.trim();
        if name.is_empty() {
            None
        } else {
            Some(name.to_owned())
        }
    };
    UblOptions {
        supplier_contact_name,
        payment_means,
        ..UblOptions::default()
    }
}
