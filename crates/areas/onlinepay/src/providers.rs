//! PayPal and Mollie join the provider registry of the `payments` area. Their refunds call the
//! refund functions of this area; the staff refund door then works for all three providers.

use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{App, Dec4, Error, Result};
use twb_payments::gateway::{PaymentProvider, ProviderFuture, register_provider};

pub struct PayPalProvider {
    config: Value,
    test_mode: bool,
}

impl PaymentProvider for PayPalProvider {
    fn provider_name(&self) -> &str {
        "paypal"
    }

    fn is_test_mode(&self) -> bool {
        self.test_mode
    }

    fn refund<'a>(
        &'a self,
        app: &'a App,
        gateway_transaction_id: &'a str,
        amount: Dec4,
        currency: &'a str,
        reason: Option<&'a str>,
    ) -> ProviderFuture<'a> {
        Box::pin(async move {
            let outcome = crate::paypal::refund(
                app,
                &self.config,
                self.test_mode,
                gateway_transaction_id,
                amount,
                currency,
                reason,
            )
            .await?;
            if outcome.success {
                Ok(json!({"success": true, "refund_id": outcome.refund_id, "raw": outcome.raw}))
            } else {
                Err(Error::new(
                    StatusCode::BAD_GATEWAY,
                    "refund_failed",
                    outcome
                        .message
                        .unwrap_or_else(|| "PayPal refused the refund.".to_owned()),
                ))
            }
        })
    }
}

pub struct MollieProvider {
    config: Value,
    test_mode: bool,
}

impl PaymentProvider for MollieProvider {
    fn provider_name(&self) -> &str {
        "mollie"
    }

    fn is_test_mode(&self) -> bool {
        self.test_mode
    }

    fn refund<'a>(
        &'a self,
        app: &'a App,
        gateway_transaction_id: &'a str,
        amount: Dec4,
        currency: &'a str,
        reason: Option<&'a str>,
    ) -> ProviderFuture<'a> {
        Box::pin(async move {
            let outcome = crate::mollie::refund(
                app,
                &self.config,
                gateway_transaction_id,
                amount,
                currency,
                reason,
            )
            .await?;
            if outcome.success {
                Ok(json!({"success": true, "refund_id": outcome.refund_id, "raw": outcome.raw}))
            } else {
                Err(Error::new(
                    StatusCode::BAD_GATEWAY,
                    "refund_failed",
                    outcome
                        .message
                        .unwrap_or_else(|| "Mollie refused the refund.".to_owned()),
                ))
            }
        })
    }
}

fn make_paypal(config: &Value, is_test_mode: bool) -> Result<Box<dyn PaymentProvider>> {
    Ok(Box::new(PayPalProvider {
        config: config.clone(),
        test_mode: is_test_mode,
    }))
}

fn make_mollie(config: &Value, is_test_mode: bool) -> Result<Box<dyn PaymentProvider>> {
    Ok(Box::new(MollieProvider {
        config: config.clone(),
        test_mode: is_test_mode,
    }))
}

/// Adds the providers of this area to the registry of `payments`.
pub fn register() {
    register_provider("paypal", make_paypal);
    register_provider("mollie", make_mollie);
}
