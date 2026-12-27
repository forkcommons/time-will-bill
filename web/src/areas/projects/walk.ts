// The pages of the walk project.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  for (const page of ["", "/edit", "/archive", "/costs", "/dashboard", "/fees", "/forecast", "/goods", "/health", "/rates", "/reprice", "/time-entries"]) {
    o.sample(`/projects/1${page}`, o.ids.project);
  }
}
