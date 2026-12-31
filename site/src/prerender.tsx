import { readFile, writeFile } from "node:fs/promises";

import { StrictMode } from "react";
import { renderToString } from "react-dom/server";

import { App } from "./App";

/** The finished page holds all its words, for search engines and for the moment before the script is there. */
const file = "dist/index.html";
const page = renderToString(
  <StrictMode>
    <App />
  </StrictMode>,
);
const html = await readFile(file, "utf8");
await writeFile(file, html.replace("<!--app-->", () => page));
