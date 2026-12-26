//! The choices and the words of badges and leaderboards, as app/routes/gamification.py and
//! app/services/gamification_service.py. The periods and the scores of the boards are in the
//! crm area (`twb_crm::gamification` and `twb_crm::rules`), which owns the leaderboard tables.

pub const BADGE_TYPES: [&str; 4] = ["achievement", "milestone", "streak", "special"];
pub const RARITIES: [&str; 4] = ["common", "rare", "epic", "legendary"];
pub const CRITERIA_TYPES: [&str; 5] = [
    "time_tracked",
    "tasks_completed",
    "projects_completed",
    "streak",
    "milestone",
];
pub const MILESTONE_TYPES: [&str; 4] = [
    "first_time_entry",
    "first_task",
    "first_project",
    "first_invoice",
];
pub const LEADERBOARD_TYPES: [&str; 5] = [
    "time_tracked",
    "tasks_completed",
    "points",
    "streak",
    "projects_completed",
];
pub const PERIODS: [&str; 4] = ["weekly", "monthly", "daily", "all_time"];

/// `GamificationService.SCORE_UNITS`: the short word of a score.
pub fn score_unit_for(leaderboard_type: &str) -> &'static str {
    match leaderboard_type {
        "time_tracked" => "hours",
        "tasks_completed" => "tasks",
        "projects_completed" => "projects",
        "points" => "pts",
        "streak" => "days",
        _ => "pts",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_match_the_old_service() {
        assert_eq!(score_unit_for("time_tracked"), "hours");
        assert_eq!(score_unit_for("tasks_completed"), "tasks");
        assert_eq!(score_unit_for("projects_completed"), "projects");
        assert_eq!(score_unit_for("streak"), "days");
        assert_eq!(score_unit_for("points"), "pts");
        assert_eq!(score_unit_for(""), "pts");
    }
}
