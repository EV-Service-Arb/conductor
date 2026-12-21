import { expect, test } from "@playwright/test";

test.skip(({ viewport }) => viewport !== null && viewport.width < 768, "a phone's windows are pages");

// the stack's DataForSEO is tests/e2e/dataforseo-fake.mjs: three plumbers about whatever point is asked
test("a scan of an area offers each Via, and is answered by the one picked", async ({ page }) => {
  await page.goto("/?scans=area&at=45.75,4.84,12");
  const launcher = page.getByRole("dialog", { name: "Rank scans" });
  await launcher.getByPlaceholder("The term, as a customer types it").fill("plombier");
  await launcher.getByLabel("The language it is typed in").getByRole("button", { name: "fr" }).click();
  await launcher.getByRole("button", { name: "3×3" }).click();
  await launcher.getByLabel("Between points").fill("0.5");
  await launcher.getByLabel("Read to").getByRole("button", { name: "20" }).click();
  const via = launcher.getByLabel("Answered by");
  await expect(via.getByRole("button", { name: "Google Places" })).toBeVisible();
  await expect(launcher.getByRole("button", { name: "Scan this area" })).toBeDisabled();
  await via.getByRole("button", { name: "DataForSEO" }).click();
  await launcher.getByRole("button", { name: "Scan this area" }).click();
  await expect(page.getByText("Fake plumber 1").first()).toBeVisible({ timeout: 60_000 });
});
