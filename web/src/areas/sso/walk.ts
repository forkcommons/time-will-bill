// The single sign-on page of one person.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/admin/sso/oidc/users/1", o.ids.member);
}
