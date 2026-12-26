//! Area `timerules`: overtime (daily and weekly, split into normal, overtime and double time with
//! their own factors) and repeating time blocks that make time entries by themselves.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

pub fn area() -> Area {
    Area::new("timerules")
        .routes(|r| {
            // Old overtime analytics door and its /api/v1 path.
            r.get(
                "/api/analytics/overtime",
                Need::signed_in().module("analytics"),
                api::overtime_analytics,
            )
            .get(
                "/api/v1/analytics/overtime",
                Need::signed_in().module("analytics"),
                api::overtime_analytics,
            )
            // The old recurring block doors.
            .get("/api/recurring-blocks", Need::signed_in(), api::list_blocks)
            .post(
                "/api/recurring-blocks",
                Need::signed_in(),
                api::create_block,
            )
            .get(
                "/api/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::get_block,
            )
            .put(
                "/api/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::update_block,
            )
            .delete(
                "/api/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::delete_block,
            )
            // The same doors under /api/v1, for the new screens.
            .get(
                "/api/v1/recurring-blocks/choices",
                Need::signed_in(),
                api::choices,
            )
            .get(
                "/api/v1/recurring-blocks",
                Need::signed_in(),
                api::list_blocks,
            )
            .post(
                "/api/v1/recurring-blocks",
                Need::signed_in(),
                api::create_block,
            )
            .get(
                "/api/v1/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::get_block,
            )
            .put(
                "/api/v1/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::update_block,
            )
            .delete(
                "/api/v1/recurring-blocks/{block_id}",
                Need::signed_in(),
                api::delete_block,
            )
            .post(
                "/api/v1/recurring-blocks/generate",
                Need::signed_in(),
                api::generate_blocks,
            )
        })
        .settings(&[
            Setting::dec("normal_factor", "1", "Factor of normal hours").person(),
            Setting::dec("overtime_factor", "1.5", "Factor of overtime hours").person(),
            Setting::dec("double_time_factor", "2", "Factor of double time hours").person(),
            Setting::dec(
                "double_time_after_hours",
                "12",
                "Hours in a day after which the hours are double time",
            )
            .person(),
        ])
        .settings_page(
            "timerules",
            &[
                "normal_factor",
                "overtime_factor",
                "double_time_factor",
                "double_time_after_hours",
            ],
        )
        .events(&[
            "recurring_block.created",
            "recurring_block.updated",
            "recurring_block.deleted",
        ])
        .job(Job::daily(
            "timerules.generate_recurring",
            0,
            5,
            store::generate_daily,
        ))
}

twb_core::export_types!(
    "timerules",
    rules::Mode,
    rules::PeriodOvertime,
    store::DailyRow,
    store::WeeklyRow,
    store::StatPeriod,
    store::DaysStatistics,
    store::Averages,
    store::MaxOvertime,
    store::OvertimeStatistics,
    store::RecurringBlock,
    store::ChoiceOption,
    store::TaskChoice,
    store::RecurringChoices,
    api::UserOvertime,
    api::OvertimeSummary,
    api::DailyPoint,
    api::OvertimeReply,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "timerules");
    }
}
