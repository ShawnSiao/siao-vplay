import { expect, test } from "@playwright/test";
import { createPlayerSubtitleFixtures } from "../src/e2e/playerSubtitleFixtures";
import { subtitleMetadata } from "../src/lib/subtitleMetadata";

test("reading a second language keeps captions visible on failure and reuses the local result", async ({ page }) => {
  const { originalSubtitle: original, translatedSubtitle: chinese } = createPlayerSubtitleFixtures("e2e-project");
  const japanese = {
    ...chinese, id: "ja", trackId: "ja", languageCode: "ja",
    segments: chinese.segments.map(segment => ({ ...segment, id: "ja-1", text: "記憶の仕組み" })),
  };
  const inventory = [original, chinese, japanese].map(subtitleMetadata);
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.addInitScript(({ original, chinese, japanese, inventory }) => {
    const state = window as unknown as {
      __TAURI_INTERNALS__: unknown; reads: string[]; finishReading: () => void; unexpected: string[];
    };
    state.reads = [];
    state.unexpected = [];
    state.__TAURI_INTERNALS__ = { convertFileSrc: () => "", invoke: async (command: string, args: { language: string; knownOriginalId?: string }) => {
      if (command !== "get_playback_subtitles") {
        state.unexpected.push(command);
        throw new Error(command);
      }
      if (!args.knownOriginalId) return [inventory, [original, args.language === "ja" ? japanese : chinese]];
      state.reads.push(args.language);
      if (args.knownOriginalId !== original.id || state.reads.length === 1) throw new Error("busy");
      await new Promise<void>(resolve => { state.finishReading = resolve; });
      return [inventory, [japanese]];
    } };
  }, { original, chinese, japanese, inventory });
  await page.setViewportSize({ width: 1100, height: 740 });
  await page.goto("/e2e/player.html?lazyTrack");
  const selector = page.getByRole("combobox", { name: "字幕显示" });
  const caption = page.locator(".caption-line.translation");
  await expect(caption).toHaveText(chinese.segments[0].text);
  await selector.selectOption("translation:ja");
  await expect(page.getByText(/译文读取失败/)).toBeVisible();
  await expect(selector).toHaveValue("bilingual:zh-cn");
  await expect(selector).toBeInViewport();
  await selector.click({ trial: true, timeout: 1000 });
  await selector.selectOption("bilingual:ja");
  await expect(selector).toHaveAttribute("aria-busy", "true");
  await expect(caption).toHaveText(chinese.segments[0].text);
  await page.evaluate(() => (window as unknown as { finishReading: () => void }).finishReading());
  await expect(caption).toHaveText("記憶の仕組み");
  await selector.selectOption("bilingual:zh-cn");
  await selector.selectOption("translation:ja");
  await expect(caption).toHaveText("記憶の仕組み");
  await expect(page.locator(".caption-line.original")).toHaveCount(0);
  expect(await page.evaluate(() => {
    const { reads, unexpected } = window as unknown as { reads: string[]; unexpected: string[] };
    return { reads, unexpected };
  })).toEqual({ reads: ["ja", "ja"], unexpected: [] });
  await page.reload();
  await expect(selector).toHaveValue("bilingual:ja");
  await expect(caption).toHaveText("記憶の仕組み");
  expect(errors).toEqual([]);
});
