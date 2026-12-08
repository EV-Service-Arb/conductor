import { expect, test } from "@playwright/test";

test("the map loads, asking for no kit by a placeholder", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => void (r.url().includes("/api/") && asked.push(r.url())));
  await page.goto("/");
  await expect(page.getByText("Nothing is at this address")).toHaveCount(0);
  await expect(page.getByRole("banner").first()).toBeVisible();
  await page.waitForLoadState("networkidle");
  expect(asked.filter((u) => /%7B|\{/.test(u))).toEqual([]);
});
