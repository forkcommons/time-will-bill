import { msg, SettingsPage, type SettingsPageDef } from "../../kit";
import { profileFields } from "./pages.ts";

const page: SettingsPageDef = {
  id: "profile",
  title: msg("Profile"),
  intro: msg("Your name and e-mail address."),
  scope: "you",
  path: "/api/v1/settings/profile",
  fields: profileFields,
};

export default function Profile() {
  return <SettingsPage page={page} />;
}
