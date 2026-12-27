// The expense and category of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/expenses/1", o.ids.expense);
  o.sample("/expenses/1/edit", o.ids.expense);
  o.sample("/expense-categories/1", o.ids.expenseCategory);
  o.sample("/expense-categories/1/edit", o.ids.expenseCategory);
}
