// Stands in until crates/areas/goals writes these types with ts-rs; then replace this file with them.
export type GoalStatus = "active" | "completed" | "failed" | "cancelled";

export interface Goal {
  id: number;
  user_id: number;
  target_hours: number;
  actual_hours: number;
  week_start_date: string;
  week_end_date: string;
  exclude_weekends: boolean;
  status: GoalStatus;
  notes: string | null;
  progress_percentage: number;
  remaining_hours: number;
  days_remaining: number;
  average_hours_per_day: number;
}

export interface GoalEntry {
  id: number;
  start_time: string;
  duration_seconds: number;
  project_name: string | null;
  client_name: string | null;
  task_name: string | null;
  notes: string | null;
}

export interface GoalDetail {
  weekly_goal: Goal;
  daily: { date: string; hours: number }[];
  time_entries: GoalEntry[];
}

export interface GoalStats {
  total_goals: number;
  completed: number;
  failed: number;
  active: number;
  cancelled: number;
  completion_rate: number;
  average_target_hours: number;
  average_actual_hours: number;
  current_streak: number;
}
