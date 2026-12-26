import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, t, useToast } from "../../kit";

export const templatesApi = "/api/v1/time-entry-templates";

/** Old `useTemplate`: count a use and open the manual time entry with the template filled in. */
export function useTemplateAction() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  return async (id: number) => {
    try {
      await api.post(`/api/templates/${id}/use`, {});
      await client.invalidateQueries({ queryKey: ["hourtemplates"] });
      await navigate(`/timer/manual?template=${id}`);
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
}

/** Minutes to hours as the API sends `default_duration`. */
export function hoursOfMinutes(minutes: number | null): number | null {
  if (minutes === null) return null;
  return Math.round((minutes / 60) * 10000) / 10000;
}
