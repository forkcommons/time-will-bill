// The pages of one person and one role.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  for (const page of ["", "/roles", "/see-as"]) o.sample(`/admin/users/1${page}`, o.ids.member);
  o.sample("/admin/roles/1", o.ids.approverRole);
  o.sample("/admin/roles/1/edit", o.ids.approverRole);
}
