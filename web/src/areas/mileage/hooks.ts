import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api } from "../../kit";
import { mileageApi, perDiemApi, ratesApi } from "./parts.tsx";
import type { MileageEntry, PerDiem, PerDiemRate } from "./types/index.ts";

export function useMileage() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["mileage", "one", id],
    queryFn: () => api.get<{ mileage: MileageEntry }>(`${mileageApi}/${encodeURIComponent(id)}`),
  });
}

export function usePerDiem() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["per-diems", "one", id],
    queryFn: () => api.get<{ per_diem: PerDiem }>(`${perDiemApi}/${encodeURIComponent(id)}`),
  });
}

export function useRate() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["rates", "one", id],
    enabled: id !== "",
    queryFn: () => api.get<PerDiemRate>(`${ratesApi}/${encodeURIComponent(id)}`),
  });
}
