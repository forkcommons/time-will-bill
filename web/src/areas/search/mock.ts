// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, type MockRoute } from "../../../mock/handle.ts";
import type { SearchEntry, SearchResult, UserHit } from "./types/index.ts";

export function mock(): MockRoute[] {
  const entries: SearchEntry[] = [
    {
      id: 1,
      projectId: 1,
      projectName: "Example project",
      clientName: "Example Client",
      taskName: "Design",
      workDate: "2026-03-04",
      startTime: "2026-03-04T09:00:00Z",
      endTime: "2026-03-04T10:30:00Z",
      durationSeconds: 5400,
      durationHours: 1.5,
      durationFormatted: "01:30:00",
      notes: "Review the plan with the client",
      tags: "review, plan",
    },
    {
      id: 2,
      projectId: 1,
      projectName: "Example project",
      clientName: "Example Client",
      taskName: null,
      workDate: "2026-03-03",
      startTime: "2026-03-03T13:00:00Z",
      endTime: "2026-03-03T14:00:00Z",
      durationSeconds: 3600,
      durationHours: 1,
      durationFormatted: "01:00:00",
      notes: "Notes for the review meeting",
      tags: "review",
    },
  ];
  const users: UserHit[] = [
    { id: 1, username: "sam", display_name: "Sam Example" },
    { id: 2, username: "alex", display_name: "Alex Example" },
  ];
  const results: SearchResult[] = [
    { type: "project", category: "project", id: 1, title: "Example project", description: "A sample project", url: "/projects/1", badge: "Project" },
    { type: "client", category: "client", id: 1, title: "Example Client", description: "A sample client", url: "/clients/1", badge: "Client" },
    { type: "task", category: "task", id: 1, title: "Design", description: "Example project", url: "/tasks/1", badge: "In Progress" },
    { type: "entry", category: "entry", id: 1, title: "Example project • Design", description: "Review the plan with the client [review]", url: "/time-entries/1/edit", badge: "01:30:00" },
  ];
  return [
    ["GET", "/api/v1/search/entries", ({ query }) => {
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const found = q
        ? entries.filter((e) => (e.notes ?? "").toLowerCase().includes(q) || (e.tags ?? "").toLowerCase().includes(q))
        : [];
      return ok(paged(found, query));
    }],
    ["GET", "/api/v1/search", ({ query }) => {
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const found = q.length < 2 ? [] : results.filter((r) => r.title.toLowerCase().includes(q) || r.description.toLowerCase().includes(q));
      return ok({ results: found, query: q, count: found.length, partial: false, errors: {} });
    }],
    ["GET", "/api/users/search", ({ query }) => {
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const found = users.filter((u) => !q || u.username.includes(q) || u.display_name.toLowerCase().includes(q));
      return ok({ users: found });
    }],
  ];
}
