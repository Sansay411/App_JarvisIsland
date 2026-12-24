// Visual QA for «Перезагрузка» (`qa/reset.html`): `?reason=budget|strict|voluntary`,
// `?screen=feed|games|game|workout|breath|step|done`, `?game=chess|checkers|battleship|sudoku|sprint|words|schulte|memory`, `?plan=1`.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import ResetApp from "./mentor/ResetApp";
import { LiveAnnouncer } from "./ui/LiveAnnouncer";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <LiveAnnouncer />
    <ResetApp />
  </StrictMode>,
);
