// The pretend program for the gantt area: `npm run dev`, the walk and tests.
// The sample projects and tasks sit around today, as in a real office.
import { ok, type MockRoute } from "../../../mock/handle.ts";
import type { GanttData, GanttItem } from "./types/index.ts";

// A day from now, as "YYYY-MM-DD" (UTC).
const day = (offset: number) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);

export function mock(): MockRoute[] {
  const ITEMS: GanttItem[] = [
    {
      id: "project-1",
      name: "Website rebuild",
      start: day(-30),
      end: day(15),
      progress: 50,
      type: "project",
      project_id: 1,
      task_id: null,
      parent: null,
      dependencies: [],
      status: null,
      color: "4F46E5",
    },
    {
      id: "task-1",
      name: "Design",
      start: day(-28),
      end: day(-18),
      progress: 100,
      type: "task",
      project_id: 1,
      task_id: 1,
      parent: "project-1",
      dependencies: [],
      status: "done",
      color: "ff00aa",
    },
    {
      id: "task-2",
      name: "Build",
      start: day(-17),
      end: day(3),
      progress: 50,
      type: "task",
      project_id: 1,
      task_id: 2,
      parent: "project-1",
      dependencies: ["task-1"],
      status: "in_progress",
      color: "4F46E5",
    },
    {
      id: "project-2",
      name: "Mobile app",
      start: day(-20),
      end: day(20),
      progress: 25,
      type: "project",
      project_id: 2,
      task_id: null,
      parent: null,
      dependencies: [],
      status: null,
      color: "12ab34",
    },
    {
      id: "task-3",
      name: "Set up",
      start: day(-20),
      end: day(-10),
      progress: 75,
      type: "task",
      project_id: 2,
      task_id: 3,
      parent: "project-2",
      dependencies: [],
      status: "review",
      color: "12ab34",
    },
    {
      id: "task-4",
      name: "Launch",
      start: day(-5),
      end: day(20),
      progress: 0,
      type: "task",
      project_id: 2,
      task_id: 4,
      parent: "project-2",
      dependencies: ["task-3"],
      status: "todo",
      color: "f59e0b",
    },
    {
      id: "project-3",
      name: "Empty project",
      start: day(-30),
      end: day(0),
      progress: 0,
      type: "project",
      project_id: 3,
      task_id: null,
      parent: null,
      dependencies: [],
      status: null,
      color: "3b82f6",
    },
  ];
  return [
    [
      "GET",
      "/api/v1/gantt",
      ({ query }) => {
        const project = query.get("project_id");
        const start = query.get("start_date") || day(-90);
        const end = query.get("end_date") || day(90);
        let items = ITEMS.filter((item) => !project || item.project_id === Number(project));
        // Tasks outside the shown range are left out; projects stay.
        items = items.filter(
          (item) => item.type === "project" || (item.end >= start && item.start <= end),
        );
        const data: GanttData = { data: items, start_date: start, end_date: end };
        return ok(data);
      },
    ],
  ];
}
