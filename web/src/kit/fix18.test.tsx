// fix18: a screen offers no file download that the program would refuse.
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { MeContext, useSees, type Me } from "./me.ts";

function Shown() {
  const sees = useSees();
  return <p>{`prices:${sees.prices} costs:${sees.costs}`}</p>;
}

const person = (permissions: string[], is_admin = false): Me =>
  ({ user: { id: 1, username: "a", name: "A", is_admin }, permissions, modules: [], settings: {} }) as unknown as Me;

it("follows the permissions, also for an administrator who may not see costs", () => {
  render(
    <MeContext.Provider value={person(["see_prices"], true)}>
      <Shown />
    </MeContext.Provider>,
  );
  expect(screen.getByText("prices:true costs:false")).toBeTruthy();
});
