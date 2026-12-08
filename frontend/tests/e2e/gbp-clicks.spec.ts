import { type Page, expect, test } from "@playwright/test";

test.skip(({ viewport }) => viewport !== null && viewport.width < 768, "a phone's outline is a sheet");

const rows = (page: Page) => page.getByRole("navigation", { name: "Outline" }).locator("li a[title]");

/** The id of the GBP an outline row's link lands on. */
async function idOf(page: Page, n: number): Promise<number> {
  const href = await rows(page).nth(n).getAttribute("href");
  const id = /(?:gmb=|\/history\/|\/gmbs\/|\/reviews\/kit\/[^/]+\/)(\d+)/.exec(href ?? "")?.[1];
  if (id === undefined) throw new Error(`row ${n}'s link names no GBP: ${href}`);
  return Number(id);
}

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

test("in a kit, a GBP of it opens in the kit; one not in it goes to the map", async ({ page }) => {
  await page.goto("/history");
  const [member, other] = [await idOf(page, 0), await idOf(page, 1)];
  const csrf = (await page.context().cookies()).find((c) => c.name.endsWith("sa_csrf"))?.value;
  if (csrf === undefined) throw new Error("no CSRF cookie in the session");
  const put = await page.request.put("/api/v1/kits/e2e-clicks", { headers: { "x-sa-csrf": csrf }, data: { name: "e2e clicks", area: null, gmbs: [member] } });
  expect(put.ok(), await put.text()).toBe(true);
  await page.goto("/reviews/kit/e2e-clicks");
  await expect(rows(page).nth(0)).toHaveAttribute("href", new RegExp(`^/reviews/kit/e2e-clicks/${member}($|\\?)`));
  await rows(page).nth(0).click();
  await expect(page).toHaveURL(new RegExp(`/reviews/kit/e2e-clicks/${member}($|\\?)`));
  await rows(page).nth(1).click();
  await expect(page).toHaveURL(new RegExp(`/\\?(.*&)?gmb=${other}($|&)`));
});
