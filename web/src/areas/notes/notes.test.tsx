import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Comments from "./Comments.tsx";
import CustomFields from "./CustomFields.tsx";
import LinkTemplates from "./LinkTemplates.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["saved_filters"],
  settings: {},
};

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows recent comments with their replies and adds a comment", async () => {
  show(<Comments />);
  expect(await screen.findByRole("heading", { level: 1, name: "Comments" })).toBeTruthy();
  expect(await screen.findByText("Please check the floor plan before Friday.", { exact: false })).toBeTruthy();
  expect(screen.getByText("Thanks, I will look today and leave a note.")).toBeTruthy();
  expect(screen.getByText("floor-plan.png")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Add Comment" }));
  const number = screen.getAllByLabelText("Number", { exact: false })[0]!;
  fireEvent.change(number, { target: { value: "nope" } });
  fireEvent.change(screen.getByLabelText("Your Comment", { exact: false }), { target: { value: "Hello from the test" } });
  fireEvent.click(screen.getByRole("button", { name: "Post Comment" }));
  expect((await screen.findAllByText("Enter the number of the project, task or quote.")).length).toBeGreaterThan(0);

  fireEvent.change(number, { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Post Comment" }));
  expect(await screen.findByText("Hello from the test", { selector: "p" })).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Reply to comment" })[0]!);
  expect(await screen.findByLabelText("Your Reply", { exact: false })).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Cancel" })[0]!);

  fireEvent.click(screen.getAllByRole("button", { name: "Delete comment" })[0]!);
  expect(await screen.findByText("Delete Comment")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
});

it("lists and creates custom field definitions", async () => {
  show(<CustomFields />);
  expect(await screen.findByRole("heading", { level: 1, name: "Custom Field Definitions" })).toBeTruthy();
  expect(await screen.findByText("Debtor Number")).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Create Custom Field" })[0]!);
  expect(await screen.findByText("Create Custom Field Definition")).toBeTruthy();
  fireEvent.change(screen.getByRole("textbox", { name: /Field Key/ }), { target: { value: "new_key" } });
  fireEvent.change(screen.getByRole("textbox", { name: /^Label/ }), { target: { value: "New Label" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("New Label")).toBeTruthy();

  fireEvent.click(screen.getByLabelText("Delete Debtor Number"));
  expect(
    await screen.findByText("Warning: 3 client(s) have a value for this custom field. Deleting this field definition will remove the field value from all 3 client(s)."),
  ).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
});

it("checks a link template before saving it", async () => {
  show(<LinkTemplates />);
  expect(await screen.findByRole("heading", { level: 1, name: "Link Templates" })).toBeTruthy();
  expect(await screen.findByText("ERP System Link")).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Create Link Template" })[0]!);
  fireEvent.change(screen.getByRole("textbox", { name: /Template Name/ }), { target: { value: "New link" } });
  fireEvent.change(screen.getByRole("textbox", { name: /URL Template/ }), { target: { value: "https://x.example.test/no-placeholder" } });
  fireEvent.change(screen.getByRole("textbox", { name: /Field Key/ }), { target: { value: "debtor_number" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(
    (await screen.findAllByText("URL template must contain {value} or %value% placeholder")).length,
  ).toBeGreaterThan(0);

  fireEvent.change(screen.getByRole("textbox", { name: /URL Template/ }), { target: { value: "https://x.example.test/{value}" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("New link")).toBeTruthy();
});

it("asks before deleting a comment attachment", async () => {
  show(<Comments />);
  expect(await screen.findByText("floor-plan.png")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Delete floor-plan.png" }));
  expect(await screen.findByText("Delete Attachment")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText("floor-plan.png")).toBeTruthy();
});
