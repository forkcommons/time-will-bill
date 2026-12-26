//! Area `search`: global search, the old search page, the mention list, team chat search and the
//! search of time entries. (Keyboard shortcuts and their screen are in the `frame` area.)

pub mod api;
pub mod chat;
pub mod rules;
pub mod store;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("search").routes(|r| {
        r.get(
            "/api/v1/search",
            Need::signed_in().token("read:projects"),
            api::search_v1,
        )
        .get("/api/search", Need::signed_in(), api::search_session)
        .get("/api/v1/search/entries", Need::signed_in(), api::entries)
        .get("/api/users/search", Need::signed_in(), api::users)
        .get(
            "/api/chat/search",
            Need::signed_in().module("team_chat"),
            api::chat_search,
        )
        .get(
            "/api/v1/team-chat/search",
            Need::signed_in().token("read:projects").module("team_chat"),
            api::chat_search_v1,
        )
    })
}

twb_core::export_types!(
    "search",
    store::SearchResult,
    store::UserHit,
    store::SearchEntry,
    twb_core::Page<store::SearchEntry>,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "search");
    }
}
