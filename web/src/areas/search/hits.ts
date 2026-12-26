// Results of the global search for the search box and Ctrl+K.
import { api } from "../../kit/api.ts";
import type { SearchResult } from "./types/index.ts";

export async function searchHits(query: string): Promise<{ label: string; to: string }[]> {
  try {
    const reply = await api.get<{ results: SearchResult[] }>("/api/v1/search", { q: query, limit: 5 });
    return reply.results.map((item) => ({ label: `${item.title} · ${item.badge}`, to: item.url }));
  } catch {
    return [];
  }
}
