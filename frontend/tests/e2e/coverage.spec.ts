import { expect, test } from "@playwright/test";

test("the coverage window opens as a page off Home, where no map draws a study", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/gbps/coverage");
  await expect(page.getByText("This page couldn’t load")).toHaveCount(0);
  expect(errors).toEqual([]);
});
