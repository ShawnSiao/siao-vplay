import { expect, test } from "@playwright/test";

test("existing translations switch locally, stay in sync with the transcript and survive reload", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.setViewportSize({ width: 960, height: 720 });
  await page.goto("/e2e/player.html?multiTrack", { waitUntil: "domcontentloaded" });
  const selector = page.getByRole("combobox", { name: "字幕显示" });
  const translated = page.locator(".caption-line.translation");
  await expect(translated).toHaveAttribute("lang", "zh-cn");
  await selector.selectOption("bilingual:ja");
  await expect(translated).toHaveAttribute("lang", "ja");
  await expect(translated).toHaveText("記憶の仕組み");
  await expect(page.getByLabel("译文语言：日本語")).toBeVisible();
  await page.getByRole("button", { name: "展开逐字稿" }).click();
  await expect(page.getByRole("region", { name: "字幕列表" }).getByText("記憶の仕組み")).toHaveAttribute("lang", "ja");
  await page.reload({ waitUntil: "domcontentloaded" });
  await expect(selector).toHaveValue("bilingual:ja");
  await expect(translated).toHaveAttribute("lang", "ja");
  await selector.selectOption("translation:zh-cn");
  await expect(page.locator(".caption-line.original")).toHaveCount(0);
  await expect(translated).toHaveText("这句话会跟随每一个单词。");
  expect(errors).toEqual([]);
});
