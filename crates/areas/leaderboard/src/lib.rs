//! Leaderboard: badges, the badge catalog and leaderboards.
//! The old program: app/models/gamification.py, app/services/gamification_service.py,
//! app/routes/gamification.py. The focus sessions (Pomodoro) live in the time area.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need};

pub fn area() -> Area {
    Area::new("leaderboard")
        .module("gamification")
        .routes(|r| {
            r.get(
                "/api/v1/gamification/me",
                Need::signed_in().token("read:users"),
                api::me,
            )
            .get(
                "/api/v1/gamification/badges",
                Need::signed_in().token("read:users"),
                api::badges,
            )
            .get(
                "/api/v1/gamification/leaderboard",
                Need::signed_in().token("read:users"),
                api::leaderboard,
            )
            // Doors of the screens.
            .get("/api/v1/leaderboard/boards", Need::signed_in(), api::boards)
            .get("/api/v1/admin/gamification", Need::admin(), api::admin_view)
            .post(
                "/api/v1/admin/gamification",
                Need::admin(),
                api::admin_action,
            )
        })
        .events(&["badge.awarded"])
        .job(Job::daily(
            "recalculate_leaderboards",
            3,
            15,
            store::job_recalculate,
        ))
        .listen("time_entry.stopped", store::on_event)
        .listen("time_entry.created", store::on_event)
        .listen("task.completed", store::on_event)
        .listen("project.created", store::on_event)
        .listen("invoice.created", store::on_event)
}

twb_core::export_types!(
    "leaderboard",
    store::Badge,
    store::UserBadge,
    store::CatalogBadge,
    store::Leaderboard,
    store::EntryUser,
    store::LeaderboardEntry,
    api::MeReply,
    api::BadgesReply,
    api::LeaderboardReply,
    api::BoardsReply,
    api::AdminReply,
    api::AdminAction,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "leaderboard");
    }
}
