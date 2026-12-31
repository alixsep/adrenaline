import "./theme.css";

import { StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";

import { App } from "./App";
import { REPOSITORY } from "./downloads";

const root = document.getElementById("app");
if (root) {
  hydrateRoot(
    root,
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

console.log(`You looked under the bonnet. There is more Rust than chrome in here: ${REPOSITORY}`);
