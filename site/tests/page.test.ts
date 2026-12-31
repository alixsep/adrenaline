import { type Browser, chromium, type Page } from "playwright-core";
import { preview, type PreviewServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";

let server: PreviewServer;
let browser: Browser;

beforeAll(async () => {
  server = await preview({ preview: { port: 0 } });
  browser = await chromium.launch({ channel: "chrome" });
});
afterAll(async () => {
  await browser.close();
  await server.close();
});

async function open(width: number, reducedMotion: "reduce" | "no-preference" = "no-preference") {
  const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion });
  const complaints: string[] = [];
  page.on("pageerror", (error) => complaints.push(error.message));
  page.on("console", (message) => {
    if (["error", "warning"].includes(message.type())) {
      complaints.push(message.text());
    }
  });
  await page.goto(server.resolvedUrls?.local[0] ?? "", { waitUntil: "networkidle" });
  return { page, complaints };
}

const partOf = (page: Page, name: string) => page.getByRole("region", { name, exact: true }).first();
const press = (area: ReturnType<typeof partOf>, name: string | RegExp) =>
  area.getByRole("button", { name, exact: true }).first().click();

test.concurrent.each([320, 768, 1440])("fits a width of %i without complaints", async (width) => {
  const { page, complaints } = await open(width);
  const height = await page.evaluate(() => document.documentElement.scrollHeight);
  for (let top = 0; top < height; top += 700) {
    await page.evaluate((top) => scrollTo({ top, behavior: "instant" }), top);
    await page.waitForTimeout(80);
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  expect(complaints).toEqual([]);
});

test.concurrent("the window opens every page, searches, and keeps a search", async () => {
  const { page, complaints } = await open(1440);
  const hero = page.locator("main > div").first();
  for (const name of [/^Albums/, /^Artists/, /^Genres/, /^Folders/, /^Inbox/, /^Checkup/, "Lyrics", /^Changes/, "Statistics", "Settings"]) {
    await press(hero, name);
  }
  await hero.getByRole("searchbox").fill("genre:rap year:>2017");
  const songs = hero.getByRole("button", { name: /^(Play|Pause) [A-Z]/ });
  expect(await songs.count()).toBe(2);
  await press(hero, "Keep as playlist");
  expect(await hero.getByRole("button", { name: "genre:rap year:>2017" }).getAttribute("aria-pressed")).toBe("true");
  await press(hero, "Close");
  await press(hero, "Open it again");
  await press(hero, "Mini player");
  await press(hero, "Full window");
  expect(await hero.getByRole("searchbox").count()).toBe(1);
  expect(complaints).toEqual([]);
});

test.concurrent("checkup and inbox leave the folder in order", async () => {
  const { page } = await open(1440);
  const part = partOf(page, "In order");
  for (const name of ["Fix 5 automatically", "Delete song", /^Inbox/, "Yes", "Remove", "Leave out", "Add 3 songs to library"]) {
    await press(part, name);
  }
  expect(await part.getByRole("list").last().getByRole("listitem").allInnerTexts()).toEqual([
    "Alixsep - Utmost Savage Mode, Pt.2.mp3",
    "Denzel Curry, PlayThatBoiZay - P.A.T..flac",
    "Eminem - The Ringer.flac",
    "Grimes - New Gods.flac",
    "Lupage - BASS DOWN LOW.mp3",
    "MPH - The Streets.mp3",
    "Pink Guy - Rice Balls.mp3",
    "Sunday Scaries, Kaleena Zanders - Dance No More.mp3",
  ]);
});

test.concurrent("a rating travels to the other computer", async () => {
  const { page } = await open(1440);
  const ratingOn = (computer: string) =>
    partOf(page, "One library").getByRole("region", { name: computer }).getByRole("group", { name: "Rating of New Gods" });
  await press(ratingOn("Desktop with Linux"), "1 star");
  await ratingOn("Laptop with Windows").locator("[aria-pressed=true][aria-label='1 star']").waitFor();
});

test.concurrent("nothing moves for those who asked for that", async () => {
  const { page } = await open(1440, "reduce");
  const before = await page.screenshot();
  await page.waitForTimeout(600);
  expect(before.equals(await page.screenshot())).toBe(true);
});
