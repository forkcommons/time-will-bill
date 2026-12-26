//! Area `languages`: the languages of the screens, the person's language and the office default.

pub mod api;
pub mod labels;
pub mod rules;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("languages")
        .routes(|r| {
            r.get("/api/v1/languages", Need::signed_in(), api::list)
                .post("/api/v1/language", Need::signed_in(), api::set_language)
                .get("/api/v1/debug/i18n", Need::admin(), api::debug_i18n)
                .get(
                    "/api/v1/set-language/{language}",
                    Need::public("sets the language and goes back to the page before"),
                    api::set_language_direct,
                )
                .get(
                    "/api/v1/i18n/set-language",
                    Need::public("sets the language and goes back to the page before"),
                    api::set_language_form,
                )
                .post(
                    "/api/v1/i18n/set-language",
                    Need::public("sets the language and goes back to the page before"),
                    api::set_language_form,
                )
        })
        .settings(&[
            Setting::choice(
                "default_locale",
                &rules::LANGUAGE_CODES,
                "en",
                "Default language of the office",
            )
            .changed_by("manage_settings"),
            Setting::choice(
                "preferred_language",
                &rules::LANGUAGE_CHOICES,
                "",
                "Language",
            )
            .person(),
        ])
        .settings_page("languages", &["default_locale"])
}

twb_core::export_types!(
    "languages",
    api::SetLanguageInput,
    api::LanguageInfo,
    api::LanguagesReply,
    api::DebugI18nReply,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "languages");
    }
}
