import "@blueprintjs/core/lib/css/blueprint.css";
import "@blueprintjs/table/lib/css/table.css";
import "@xyflow/react/dist/style.css";
import "./styles.css";

import { Classes, HotkeysProvider } from "@blueprintjs/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";

document.body.classList.add(Classes.DARK);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <HotkeysProvider>
      <App />
    </HotkeysProvider>
  </StrictMode>,
);
