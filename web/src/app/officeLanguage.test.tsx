import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { mockFetch, ok } from "../../mock/handle.ts";
import { t } from "../kit/t.ts";
import { useOfficeLanguage } from "./officeLanguage.ts";

function Shown() {
  const ready = useOfficeLanguage();
  return ready ? <p>{t("Sign in")}</p> : <p>wait</p>;
}

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.unstubAllGlobals();
});

it("uses the office default language when this browser has no choice of its own", async () => {
  vi.stubGlobal("fetch", mockFetch([["GET", "/api/v1/info", () => ok({ default_locale: "fr" })]]));
  render(<Shown />);
  expect(await screen.findByText("Se connecter")).toBeTruthy();
  expect(document.documentElement.lang).toBe("fr");
});

it("keeps the language chosen in this browser", async () => {
  localStorage.setItem("twb.language", "de");
  vi.stubGlobal("fetch", mockFetch([]));
  render(<Shown />);
  expect(await screen.findByText("anmelden")).toBeTruthy();
  expect(document.documentElement.lang).toBe("de");
});
