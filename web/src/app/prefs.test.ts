import { describe, expect, it } from "vitest";
import { applyLook, newerServerTheme } from "./prefs.ts";

describe("the chosen look", () => {
  it("puts the theme variables on the page and removes the old ones", () => {
    const root = document.createElement("div");
    const first = applyLook(root, [
      { name: "--twb-accent-light", value: "#123456" },
      { name: "--twb-accent-dark", value: "#abcdef" },
      { name: "--radius", value: "0px" },
      { name: "--twb-font-size", value: "18px" },
      { name: "--twb-sidebar-width", value: "8rem" },
    ], []);
    expect(root.style.getPropertyValue("--twb-accent-light")).toBe("#123456");
    expect(root.style.getPropertyValue("--twb-accent-dark")).toBe("#abcdef");
    expect(root.style.getPropertyValue("--radius")).toBe("0px");
    expect(root.style.getPropertyValue("--twb-font-size")).toBe("18px");
    expect(root.style.getPropertyValue("--twb-sidebar-width")).toBe("8rem");
    const second = applyLook(root, [{ name: "--radius", value: "999px" }], first);
    expect(root.style.getPropertyValue("--twb-accent-light")).toBe("");
    expect(root.style.getPropertyValue("--twb-font-size")).toBe("");
    expect(root.style.getPropertyValue("--radius")).toBe("999px");
    expect(second).toEqual(["--radius"]);
  });
});

describe("the server theme", () => {
  it("wins only when it changes, not over a new local choice", () => {
    const first = newerServerTheme(null, "light");
    expect(first.adopt).toBe(false);
    expect(first.seen).toBe("light");
    // The local choice is dark and the save is on its way or failed: the old server value stays.
    expect(newerServerTheme("light", "light").adopt).toBe(false);
    // The server value really changed elsewhere.
    expect(newerServerTheme("light", "dark").adopt).toBe(true);
    expect(newerServerTheme("light", "dark").seen).toBe("dark");
    expect(newerServerTheme("dark", undefined)).toEqual({ adopt: false, seen: "dark" });
  });
});
