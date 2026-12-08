import { type Page, expect, test } from "@playwright/test";

test.skip(({ viewport }) => viewport !== null && viewport.width < 768, "a phone's outline is a sheet");
test.describe.configure({ mode: "serial" }); // one seed of the session's GBPs

/** Two GBPs of the session's to click, made once: a gmail and two verifying GBPs, no Google asked. */
async function seed(page: Page): Promise<number[]> {
  const csrf = (await page.context().cookies()).find((c) => c.name.endsWith("sa_csrf"))?.value;
  if (csrf === undefined) throw new Error("no CSRF cookie in the session");
  const headers = { "x-sa-csrf": csrf };
  type Listed = { gmails: { id: number; gmail: string }[]; gmbs: { id: number; name: string }[] };
  const list = async () => (await (await page.request.get("/api/v1/gmails")).json()) as Listed;
  let now = await list();
  let gmail = now.gmails.find((g) => g.gmail === "e2e-clicks@gmail.com");
  if (gmail === undefined) {
    const made = await page.request.post("/api/v1/gmails", { headers, data: { gmail: "e2e-clicks@gmail.com" } });
    expect(made.ok(), await made.text()).toBe(true);
    gmail = (await made.json()) as { id: number; gmail: string };
  }
  for (const [name, lng] of [["e2e clicks A", 4.83], ["e2e clicks B", 4.85]] as const) {
    if (now.gmbs.some((g) => g.name === name)) continue;
    const made = await page.request.post("/api/v1/gmbs", { headers, data: { name, trade: "gcid:plumber", state: "verifying", gmail_id: gmail.id, country: "FR", location: { lat: 45.75, lng } } });
    expect(made.ok(), await made.text()).toBe(true);
  }
  now = await list();
  return ["e2e clicks A", "e2e clicks B"].map((n) => now.gmbs.find((g) => g.name === n)!.id);
}

const rows = (page: Page) => page.getByRole("navigation", { name: "Outline" }).locator("li[draggable] a[title]");

/** The id of the GBP an outline row's link lands on. */
async function idOf(page: Page, n: number): Promise<number> {
  const href = await rows(page).nth(n).getAttribute("href");
  const id = /(?:gmb=|\/history\/|\/gmbs\/)(\d+)/.exec(href ?? "")?.[1];
  if (id === undefined) throw new Error(`row ${n}'s link names no GBP: ${href}`);
  return Number(id);
}

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await seed(page);
});

test("a GBP's row, on a page about no GBP, goes to the map with its card", async ({ page }) => {
  await page.goto("/email");
  const id = await idOf(page, 0);
  await expect(rows(page).first()).toHaveAttribute("href", new RegExp(`^/\\?(.*&)?gmb=${id}($|&)`));
  await rows(page).first().click();
  await expect(page).toHaveURL(new RegExp(`/\\?(.*&)?gmb=${id}($|&)`));
});

test("in Profile History a GBP's row opens its history, and in its reviews its board", async ({ page }) => {
  await page.goto("/history");
  const id = await idOf(page, 0);
  await rows(page).first().click();
  await expect(page).toHaveURL(new RegExp(`/history/${id}($|\\?)`));
  await page.goto("/history/reviews");
  await rows(page).first().click();
  await expect(page).toHaveURL(new RegExp(`/history/reviews/gmbs/${id}($|\\?)`));
});
