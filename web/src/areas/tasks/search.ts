import { api } from "../../kit/api.ts";
import type { SearchHit } from "../../kit/area.ts";
import type { TaskListReply } from "./types/index.ts";

/** Tasks whose name or description holds the words; used by the search box and Ctrl+K. */
export async function search(query: string): Promise<SearchHit[]> {
  const reply = await api.get<TaskListReply>("/api/v1/tasks", { q: query, per_page: 5 });
  return reply.items.map((task) => ({ label: task.name, to: `/tasks/${task.id}` }));
}
