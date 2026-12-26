// The pretend program for the leaderboard area: `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Badge,
  BoardsReply,
  CatalogBadge,
  Leaderboard,
  LeaderboardEntry,
  LeaderboardReply,
  MeReply,
  UserBadge,
} from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  const defaultBadges = (): Badge[] => [
    {
      id: 1,
      name: "First Entry",
      description: "Log your first time entry",
      icon: "fa-play",
      badge_type: "milestone",
      criteria: { type: "milestone", milestone_type: "first_time_entry" },
      points: 10,
      rarity: "common",
      is_active: true,
    },
    {
      id: 2,
      name: "10 Hours Tracked",
      description: "Track 10 billable hours",
      icon: "fa-clock",
      badge_type: "achievement",
      criteria: { type: "time_tracked", target_hours: 10 },
      points: 25,
      rarity: "common",
      is_active: true,
    },
    {
      id: 3,
      name: "7-Day Streak",
      description: "Log time 7 days in a row",
      icon: "fa-fire",
      badge_type: "streak",
      criteria: { type: "streak", target_days: 7 },
      points: 50,
      rarity: "rare",
      is_active: true,
    },
    {
      id: 4,
      name: "First Task",
      description: "Complete your first task",
      icon: "fa-check",
      badge_type: "milestone",
      criteria: { type: "milestone", milestone_type: "first_task" },
      points: 15,
      rarity: "common",
      is_active: true,
    },
    {
      id: 5,
      name: "Task Master",
      description: "Complete 25 tasks",
      icon: "fa-tasks",
      badge_type: "achievement",
      criteria: { type: "tasks_completed", target_count: 25 },
      points: 75,
      rarity: "epic",
      is_active: true,
    },
    {
      id: 6,
      name: "Project Closer",
      description: "Complete a project",
      icon: "fa-flag-checkered",
      badge_type: "achievement",
      criteria: { type: "projects_completed", target_count: 1 },
      points: 40,
      rarity: "rare",
      is_active: true,
    },
  ];
  let badges: Badge[] = defaultBadges();
  let nextBadgeId = 7;
  const earned: UserBadge[] = [
    {
      id: 1,
      user_id: 1,
      badge_id: 1,
      badge: badges[0]!,
      earned_at: NOW,
      progress: 100,
      metadata: null,
    },
  ];
  let boards: Leaderboard[] = [
    {
      id: 1,
      name: "Weekly Hours",
      description: "Hours tracked this week",
      leaderboard_type: "time_tracked",
      period: "weekly",
      scope: "global",
      config: null,
      is_active: true,
    },
  ];
  let nextBoardId = 2;
  const users = [
    { id: 2, username: "ann", display_name: "Ann Example", avatar_url: null },
    { id: 1, username: "sam", display_name: "Sam Example", avatar_url: null },
    { id: 3, username: "bob", display_name: "Bob Example", avatar_url: null },
  ];
  const entriesFor = (board: Leaderboard): LeaderboardEntry[] =>
    board.leaderboard_type === "time_tracked"
      ? [
          { id: 1, leaderboard_id: board.id, user_id: 2, rank: 1, score: 12.5, period_start: "2026-03-02T00:00:00Z", period_end: "2026-03-08T23:59:59Z", user: users[0]! },
          { id: 2, leaderboard_id: board.id, user_id: 1, rank: 2, score: 8, period_start: "2026-03-02T00:00:00Z", period_end: "2026-03-08T23:59:59Z", user: users[1]! },
          { id: 3, leaderboard_id: board.id, user_id: 3, rank: 3, score: 3.5, period_start: "2026-03-02T00:00:00Z", period_end: "2026-03-08T23:59:59Z", user: users[2]! },
        ]
      : [
          { id: 1, leaderboard_id: board.id, user_id: 1, rank: 1, score: 3, period_start: "2026-03-02T00:00:00Z", period_end: "2026-03-08T23:59:59Z", user: users[1]! },
          { id: 2, leaderboard_id: board.id, user_id: 2, rank: 2, score: 2, period_start: "2026-03-02T00:00:00Z", period_end: "2026-03-08T23:59:59Z", user: users[0]! },
        ];
  const catalog = (): CatalogBadge[] =>
    badges
      .filter((b) => b.is_active)
      .map((b) => {
        const got = earned.find((e) => e.badge_id === b.id);
        if (got) {
          return {
            ...b,
            earned: true,
            earned_at: got.earned_at,
            progress: 100,
            current: null,
            target: null,
            unit: null,
          };
        }
        const progress: Record<number, { current: number; target: number; unit: string | null; progress: number }> = {
          2: { current: 4, target: 10, unit: "hours", progress: 40 },
          3: { current: 3, target: 7, unit: "days", progress: 43 },
          4: { current: 0, target: 1, unit: null, progress: 0 },
          5: { current: 2, target: 25, unit: "tasks", progress: 8 },
          6: { current: 0, target: 1, unit: "projects", progress: 0 },
        };
        const p = progress[b.id] ?? { current: 0, target: 0, unit: null, progress: 0 };
        return { ...b, earned: false, earned_at: null, ...p };
      });
  const points = () => earned.reduce((sum, e) => sum + e.badge.points, 0);
  return [
    ["GET", "/api/v1/gamification/me", () => {
      const reply: MeReply = { badges: earned, points: points(), streak: 3, catalog: catalog() };
      return ok(reply);
    }],
    ["GET", "/api/v1/gamification/badges", () =>
      ok({ badges: badges.filter((b) => b.is_active).sort((a, b) => a.points - b.points) }),
    ],
    ["GET", "/api/v1/gamification/leaderboard", ({ query }) => {
      const id = query.get("board_id");
      const board = id ? boards.find((b) => b.id === Number(id)) : boards.find((b) => b.is_active);
      if (!board) {
        const reply: LeaderboardReply = { leaderboard: null, entries: [], my_rank: null };
        return ok(reply);
      }
      const limit = Math.min(Math.max(Number(query.get("limit")) || 50, 1), 100);
      const entries = entriesFor(board);
      const reply: LeaderboardReply = {
        leaderboard: board,
        entries: entries.slice(0, limit),
        my_rank: entries.find((e) => e.user_id === 1) ?? null,
      };
      return ok(reply);
    }],
    ["GET", "/api/v1/leaderboard/view", ({ query }) => {
      const id = query.get("board_id");
      const board = id ? boards.find((b) => b.id === Number(id)) : boards.find((b) => b.is_active);
      if (!board) {
        const reply: LeaderboardReply = { leaderboard: null, entries: [], my_rank: null };
        return ok(reply);
      }
      const limit = Math.min(Math.max(Number(query.get("limit")) || 50, 1), 100);
      const entries = entriesFor(board);
      const reply: LeaderboardReply = {
        leaderboard: board,
        entries: entries.slice(0, limit),
        my_rank: entries.find((e) => e.user_id === 1) ?? null,
      };
      return ok(reply);
    }],
    ["GET", "/api/v1/leaderboard/boards", () => {
      const reply: BoardsReply = {
        boards: boards.filter((b) => b.is_active).sort((a, b) => a.name.localeCompare(b.name)),
      };
      return ok(reply);
    }],
    ["GET", "/api/v1/admin/gamification", () =>
      ok({
        badges: [...badges].sort((a, b) => a.name.localeCompare(b.name)),
        boards: [...boards].sort((a, b) => a.name.localeCompare(b.name)),
      }),
    ],
    ["POST", "/api/v1/admin/gamification", ({ body }) => {
      const input = (body ?? {}) as {
        action?: string;
        badge_id?: number;
        board_id?: number;
        name?: string;
        description?: string;
        icon?: string;
        points?: number;
        badge_type?: string;
        rarity?: string;
        criteria_type?: string;
        target?: number;
        milestone_type?: string;
        leaderboard_type?: string;
        period?: string;
      };
      const name = (input.name ?? "").trim();
      if (input.action === "badge") {
        if (!name) return ok({ message: null });
        const criteria: Record<string, string | number> = { type: input.criteria_type || "time_tracked" };
        if ((input.criteria_type || "time_tracked") === "milestone") {
          criteria.milestone_type = input.milestone_type || "first_time_entry";
        } else if (criteria.type === "time_tracked") {
          criteria.target_hours = Number(input.target ?? 10);
        } else if (criteria.type === "streak") {
          criteria.target_days = Number(input.target ?? 7);
        } else {
          criteria.target_count = Number(input.target ?? 1);
        }
        const badge: Badge = {
          id: nextBadgeId++,
          name,
          description: (input.description ?? "").trim() || null,
          icon: (input.icon ?? "").trim() || "fa-medal",
          badge_type: input.badge_type || "achievement",
          criteria,
          points: Number(input.points) || 10,
          rarity: input.rarity || "common",
          is_active: true,
        };
        badges = [...badges, badge];
        return ok({ message: "Badge created" });
      }
      if (input.action === "toggle_badge") {
        const badge = badges.find((b) => b.id === Number(input.badge_id));
        if (!badge) return ok({ message: null });
        badge.is_active = !badge.is_active;
        return ok({ message: badge.is_active ? "Badge activated" : "Badge deactivated" });
      }
      if (input.action === "toggle_leaderboard") {
        const board = boards.find((b) => b.id === Number(input.board_id));
        if (!board) return ok({ message: null });
        board.is_active = !board.is_active;
        return ok({ message: board.is_active ? "Leaderboard activated" : "Leaderboard deactivated" });
      }
      if (input.action === "leaderboard") {
        if (!name) return ok({ message: null });
        const board: Leaderboard = {
          id: nextBoardId++,
          name,
          description: (input.description ?? "").trim() || null,
          leaderboard_type: input.leaderboard_type || "time_tracked",
          period: input.period || "weekly",
          scope: "global",
          config: null,
          is_active: true,
        };
        boards = [...boards, board];
        return ok({ message: "Leaderboard created" });
      }
      return problem(400, "Unknown action.");
    }],
  ];
}
