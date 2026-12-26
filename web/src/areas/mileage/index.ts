import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const mileage = "mileage";
const perDiem = "per_diem";
const ratesView = "per_diem_rates.view";

export const routes: Area["routes"] = [
  { path: "/mileage", module: mileage, load: () => import("./List.tsx") },
  { path: "/mileage/new", module: mileage, load: () => import("./Create.tsx") },
  { path: "/mileage/gps", module: mileage, load: () => import("./Gps.tsx") },
  { path: "/mileage/:id", module: mileage, sample: "/mileage/1", load: () => import("./Detail.tsx") },
  { path: "/mileage/:id/edit", module: mileage, sample: "/mileage/1/edit", load: () => import("./Edit.tsx") },
  { path: "/per-diem", module: perDiem, load: () => import("./PerDiemList.tsx") },
  { path: "/per-diem/new", module: perDiem, load: () => import("./PerDiemCreate.tsx") },
  { path: "/per-diem/rates", module: perDiem, permission: ratesView, load: () => import("./RatesList.tsx") },
  { path: "/per-diem/rates/new", module: perDiem, permission: "per_diem_rates.create", load: () => import("./RateEdit.tsx") },
  { path: "/per-diem/rates/:id/edit", module: perDiem, permission: "per_diem_rates.edit", sample: "/per-diem/rates/1/edit", load: () => import("./RateEdit.tsx") },
  { path: "/per-diem/:id", module: perDiem, sample: "/per-diem/1", load: () => import("./PerDiemDetail.tsx") },
  { path: "/per-diem/:id/edit", module: perDiem, sample: "/per-diem/1/edit", load: () => import("./PerDiemEdit.tsx") },
];

export const menu: Area["menu"] = [
  { id: "mileage", group: "money", label: msg("Mileage"), to: "/mileage", module: mileage },
  { id: "per_diem", group: "money", label: msg("Per Diem"), to: "/per-diem", module: perDiem },
];
