import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api } from "../../kit";
import { goalsApi } from "./parts.tsx";
import type { GoalDetail } from "./types/index.ts";

export function useGoal() {
  const { id = "" } = useParams();
  return useQuery({ queryKey: ["goals", "one", id], queryFn: () => api.get<GoalDetail>(`${goalsApi}/${encodeURIComponent(id)}`) });
}
