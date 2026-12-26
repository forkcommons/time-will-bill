// The pretend program for the timerules area: `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { OvertimeReply, RecurringBlock, RecurringChoices } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  const reply: OvertimeReply = {
    period: "range",
    start_date: "2026-02-02",
    end_date: "2026-03-04",
    users: [
      {
        username: "Sam Example",
        regular_hours: 22,
        overtime_hours: 6,
        double_time_hours: 1,
        undertime_hours: 2,
        days_under: 1,
        total_hours: 29,
        days_with_overtime: 2,
      },
    ],
    summary: {
      total_regular_hours: 22,
      total_overtime_hours: 6,
      total_double_time_hours: 1,
      total_undertime_hours: 2,
      days_under: 1,
      total_hours: 29,
      overtime_percentage: 20.7,
      total_weighted_hours: 33,
    },
    daily_breakdown: [
      {
        date: "2026-03-02",
        regular_hours: 8,
        overtime_hours: 2,
        double_time_hours: 0,
        undertime_hours: 0,
        is_undertime: false,
        total_hours: 10,
      },
      {
        date: "2026-03-03",
        regular_hours: 6,
        overtime_hours: 0,
        double_time_hours: 0,
        undertime_hours: 2,
        is_undertime: true,
        total_hours: 6,
      },
      {
        date: "2026-03-04",
        regular_hours: 8,
        overtime_hours: 4,
        double_time_hours: 1,
        undertime_hours: 0,
        is_undertime: false,
        total_hours: 13,
      },
    ],
  };

  const choices: RecurringChoices = {
    projects: [{ id: 1, name: "Website rebuild" }],
    tasks: [{ id: 1, project_id: 1, name: "Design", project_name: "Website rebuild" }],
  };

  let blocks: RecurringBlock[] = [
    {
      id: 1,
      user_id: 1,
      project_id: 1,
      task_id: 1,
      name: "Morning standup",
      recurrence: "weekly",
      weekdays: "mon,wed,fri",
      start_time_local: "09:00",
      end_time_local: "10:00",
      starts_on: "2026-01-05",
      ends_on: null,
      is_active: true,
      notes: "Daily standup with the team.",
      tags: "standup",
      billable: true,
      last_generated_at: "2026-03-04T00:05:00Z",
      created_at: "2026-01-02T08:00:00Z",
      updated_at: "2026-01-02T08:00:00Z",
      project_name: "Website rebuild",
    },
  ];

  const field = (body: unknown, key: string, fallback: unknown) => {
    const input = (body ?? {}) as Record<string, unknown>;
    return key in input ? input[key] : fallback;
  };

  const makeBlock = (id: number, body: unknown, existing?: RecurringBlock): RecurringBlock => {
    const projectId = Number(field(body, "project_id", existing?.project_id ?? 1)) || 1;
    const taskRaw = field(body, "task_id", existing?.task_id ?? null);
    const taskId = taskRaw === null || taskRaw === "" ? null : Number(taskRaw);
    const choicesProject = choices.projects.find((p) => p.id === projectId);
    return {
      id,
      user_id: existing?.user_id ?? 1,
      project_id: projectId,
      task_id: taskId,
      name: String(field(body, "name", existing?.name ?? "")),
      recurrence: String(field(body, "recurrence", existing?.recurrence ?? "weekly")),
      weekdays: field(body, "weekdays", existing?.weekdays ?? "") as string | null,
      start_time_local: String(field(body, "start_time_local", existing?.start_time_local ?? "09:00")),
      end_time_local: String(field(body, "end_time_local", existing?.end_time_local ?? "10:00")),
      starts_on: (field(body, "starts_on", existing?.starts_on ?? null) as string | null) || null,
      ends_on: (field(body, "ends_on", existing?.ends_on ?? null) as string | null) || null,
      is_active: Boolean(field(body, "is_active", existing?.is_active ?? true)),
      notes: (field(body, "notes", existing?.notes ?? null) as string | null) || null,
      tags: (field(body, "tags", existing?.tags ?? null) as string | null) || null,
      billable: Boolean(field(body, "billable", existing?.billable ?? true)),
      last_generated_at: existing?.last_generated_at ?? null,
      created_at: existing?.created_at ?? now,
      updated_at: now,
      project_name: choicesProject?.name ?? existing?.project_name ?? "Unknown Project",
    };
  };

  return [
    ["GET", "/api/analytics/overtime", () => ok(reply)],
    ["GET", "/api/v1/analytics/overtime", () => ok(reply)],
    ["GET", "/api/v1/recurring-blocks/choices", () => ok(choices)],
    ["GET", "/api/v1/recurring-blocks", () => ok({ blocks })],
    [
      "POST",
      "/api/v1/recurring-blocks",
      ({ body }) => {
        const block = makeBlock(Math.max(0, ...blocks.map((b) => b.id)) + 1, body);
        blocks = [block, ...blocks];
        return ok({ success: true, block });
      },
    ],
    [
      "POST",
      "/api/v1/recurring-blocks/generate",
      () => ok({ success: true, created: 2 }),
    ],
    [
      "GET",
      "/api/v1/recurring-blocks/:block_id",
      ({ params }) => {
        const block = blocks.find((b) => b.id === Number(params.block_id));
        return block ? ok(block) : problem(404, "Recurring block not found");
      },
    ],
    [
      "PUT",
      "/api/v1/recurring-blocks/:block_id",
      ({ params, body }) => {
        const index = blocks.findIndex((b) => b.id === Number(params.block_id));
        if (index < 0) return problem(404, "Recurring block not found");
        const block = makeBlock(blocks[index]!.id, body, blocks[index]);
        blocks[index] = block;
        return ok({ success: true, block });
      },
    ],
    [
      "DELETE",
      "/api/v1/recurring-blocks/:block_id",
      ({ params }) => {
        const index = blocks.findIndex((b) => b.id === Number(params.block_id));
        if (index < 0) return problem(404, "Recurring block not found");
        blocks.splice(index, 1);
        return ok({ success: true });
      },
    ],
  ];
}
