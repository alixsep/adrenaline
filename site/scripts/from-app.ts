import { mkdir, readFile, writeFile } from "node:fs/promises";

const APP = new URL("../../src/app/", import.meta.url);
const TARGET = new URL("../src/from-app/", import.meta.url);
const NOTE = "Made by scripts/from-app.ts out of the app's own files";

const read = (file: string) => readFile(new URL(file, APP), "utf8");

function propertiesOf(slint: string, type: string): [name: string, value: string][] {
  const pattern = new RegExp(`property <${type}> ([a-z-]+): "?([^";]+)"?;`, "g");
  const found = Array.from(slint.matchAll(pattern), ([, name = "", value = ""]): [string, string] => [name, value]);
  if (found.length === 0) {
    throw new Error(`The app has no properties of the type ${type} any more`);
  }
  return found;
}

function iconsOf(slint: string): Record<string, string> {
  const icons = Object.fromEntries(propertiesOf(slint, "string"));
  return Object.fromEntries(Object.entries(icons).map(([name, path]) => [name, icons[path] ?? path]));
}

function swatchesOf(rust: string): string[] {
  const list = /const SWATCHES.*?= \[(.*?)\];/s.exec(rust)?.[1] ?? "";
  const colours = Array.from(list.matchAll(/\[([^\]]+)\]/g), ([, bytes = ""]) => `#${bytes.replaceAll(/0x|[, ]/g, "")}`);
  if (colours.length === 0) {
    throw new Error("The app has no swatches any more");
  }
  return colours;
}

const theme = await read("ui/theme.slint");
const sizes = [...propertiesOf(theme, "color"), ...propertiesOf(theme, "length")];
const icons = iconsOf(await read("ui/icons.slint"));
const swatches = swatchesOf(await read("preferences.rs"));

await mkdir(TARGET, { recursive: true });
await writeFile(
  new URL("theme.css", TARGET),
  `/* ${NOTE} */\n:root {\n${sizes.map(([name, value]) => `  --${name}: ${value};\n`).join("")}}\n`,
);
await writeFile(
  new URL("app.ts", TARGET),
  `/** ${NOTE} */\nexport const icons = ${JSON.stringify(icons, null, 2)};\n\nexport const swatches = ${JSON.stringify(swatches)};\n`,
);
