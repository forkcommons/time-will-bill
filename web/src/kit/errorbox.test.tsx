import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { ApiError } from "./api.ts";
import { ErrorBox } from "./ui.tsx";

afterEach(cleanup);

const refused = (status: number, read: boolean) => {
  const e = new ApiError(status, "This is not yours to see.");
  e.read = read;
  return e;
};

test("a read that is refused or gone is a page that says so and leads back", () => {
  render(<ErrorBox error={refused(403, true)} />);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toContain("No permission");
  expect(screen.getByRole("link").getAttribute("href")).toBe("/");
  cleanup();
  render(<ErrorBox error={refused(404, true)} />);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toContain("Not found");
});

test("a refused action stays a line on the page it was tried on", () => {
  render(<ErrorBox error={refused(403, false)} />);
  expect(screen.queryByRole("heading")).toBeNull();
  expect(screen.getByRole("alert").textContent).toContain("This is not yours to see.");
});
