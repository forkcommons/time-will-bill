import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./app/App.tsx";
import { applyTheme, stored, type Theme } from "./app/prefs.ts";
import { loadLanguage, setPseudo } from "./kit/t.ts";
import "./kit/tokens.css";
import "./kit/kit.css";
import "./app/frame.css";
import "./app/look.css";

applyTheme((stored("twb.theme") as Theme | null) ?? "system");
setPseudo(stored("twb.pseudo") === "1");

await loadLanguage(stored("twb.language") ?? "en");
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
