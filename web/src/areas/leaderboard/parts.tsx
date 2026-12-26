// The words and colours of badges, ranks and periods that the screens share.
import { t, type Tone } from "../../kit";

export const leaderboardApi = "/api/v1/gamification";
export const adminApi = "/api/v1/admin/gamification";
export const boardsApi = "/api/v1/leaderboard/boards";
export const viewApi = "/api/v1/leaderboard/view";

export function rarityTone(rarity: string): Tone {
  if (rarity === "legendary") return "warn";
  if (rarity === "epic") return "info";
  if (rarity === "rare") return "info";
  return "neutral";
}

export function rarityLabel(rarity: string): string {
  if (rarity === "common") return t("common");
  if (rarity === "rare") return t("rare");
  if (rarity === "epic") return t("epic");
  if (rarity === "legendary") return t("legendary");
  return rarity;
}

export function badgeTypeLabel(kind: string): string {
  if (kind === "achievement") return t("achievement");
  if (kind === "milestone") return t("milestone");
  if (kind === "streak") return t("streak");
  if (kind === "special") return t("special");
  return kind;
}

export function leaderboardTypeLabel(kind: string): string {
  if (kind === "time_tracked") return t("time tracked");
  if (kind === "tasks_completed") return t("tasks completed");
  if (kind === "projects_completed") return t("projects completed");
  if (kind === "points") return t("points");
  if (kind === "streak") return t("streak");
  return kind;
}

export function periodLabel(period: string): string {
  if (period === "daily") return t("daily");
  if (period === "weekly") return t("weekly");
  if (period === "monthly") return t("monthly");
  if (period === "all_time") return t("all time");
  return period;
}

/** The unit of a score and the number of decimals the old page wrote. */
export function scoreUnit(leaderboardType: string): { unit: string; decimals: number } {
  if (leaderboardType === "time_tracked") return { unit: t("hours"), decimals: 1 };
  if (leaderboardType === "tasks_completed") return { unit: t("tasks"), decimals: 0 };
  if (leaderboardType === "projects_completed") return { unit: t("projects"), decimals: 0 };
  if (leaderboardType === "streak") return { unit: t("days"), decimals: 0 };
  return { unit: t("pts"), decimals: 2 };
}

/** The unit word of the progress of an unearned badge. */
export function progressUnit(unit: string | null): string {
  if (unit === "hours") return t("hours");
  if (unit === "tasks") return t("tasks");
  if (unit === "projects") return t("projects");
  if (unit === "days") return t("days");
  return unit ?? "";
}
