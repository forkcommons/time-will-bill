// fix20: allowed/useCan use the permission list of the server, also for an administrator; a rate
// shows its decimals (at least the currency's, at most four).
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { formatRate } from "./format.ts";
import { MeContext, allowed, useCan, type Me } from "./me.ts";

const person = (permissions: string[], is_admin = false): Me =>
  ({ user: { id: 1, username: "a", name: "A", is_admin }, permissions, modules: [], settings: {} }) as unknown as Me;

it("an administrator has only the permissions in the list, and admin for the admin marker", () => {
  const admin = person([], true);
  expect(allowed(admin, { permission: "manage_settings" })).toBe(false);
  expect(allowed(admin, { permission: "admin" })).toBe(true);
  expect(allowed(admin, { permission: ["manage_settings", "admin"] })).toBe(true);
  expect(allowed(person(["manage_settings"], true), { permission: "manage_settings" })).toBe(true);
  expect(allowed(person([], false), { permission: "admin" })).toBe(false);
});

function Shown() {
  const can = useCan();
  return <p>{`settings:${can("manage_settings")}`}</p>;
}

it("useCan gives an administrator without the permission false", () => {
  render(
    <MeContext.Provider value={person([], true)}>
      <Shown />
    </MeContext.Provider>,
  );
  expect(screen.getByText("settings:false")).toBeTruthy();
});

it("a rate prints its decimals, at least the currency's and at most four", () => {
  expect(formatRate("33.3333", "EUR")).toContain("33.3333");
  expect(formatRate("100", "EUR")).toContain("100.00");
  expect(formatRate("10.555", "BHD")).toContain("10.555");
  expect(formatRate("1101", "JPY")).not.toMatch(/\.\d/);
  expect(formatRate("33.3333", "JPY")).toContain("33.3333");
});
