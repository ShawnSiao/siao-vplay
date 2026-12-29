import { expect, test } from "@playwright/test";
import settingsSchema from "../contracts/ai-service-settings.schema.json" with { type: "json" };
import { previewNetworkSettings } from "../src/features/environment-settings/previewData";

test("AI usage is local, opt-in to view and fits the compact settings panel", async ({ page }) => {
  const settings = settingsSchema.examples.find(value => value.services.length > 0)!;
  await page.addInitScript(({ settings, network }) => {
    const state = window as unknown as { __TAURI_INTERNALS__: unknown; usageReads: number };
    state.usageReads = 0;
    state.__TAURI_INTERNALS__ = { invoke: async (command: string, args?: { serviceId?: string }) => {
      if (command === "get_ai_service_settings") return settings;
      if (command === "get_network_settings") return network;
      if (command === "get_ai_service_usage" && args?.serviceId === settings.defaultServiceId) {
        state.usageReads++;
        return { entries: [{
          modelId: "test-model", activity: "translation", attempts: 2, failures: 0, retries: 0, elapsedMs: 900,
          input: { tokens: 540, reports: 2 }, output: { tokens: 110, reports: 1 }, cached: { tokens: 0, reports: 0 },
        }] };
      }
      throw new Error(`Unexpected fixture IPC: ${command}`);
    } };
  }, { settings, network: previewNetworkSettings });
  await page.setViewportSize({ width: 960, height: 640 });
  await page.goto("/e2e/runtime.html?environment");
  const dialog = page.getByRole("dialog", { name: "设置" });
  await dialog.getByRole("tab", { name: "AI 服务" }).click();
  const toggle = dialog.getByRole("button", { name: /API 任务用量/ });
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(await page.evaluate(() => (window as unknown as { usageReads: number }).usageReads)).toBe(0);
  await toggle.click();
  await expect(dialog.getByText("字幕翻译 · test-model")).toBeVisible();
  await expect(dialog.getByText("缓存命中 未知")).toBeVisible();
  await expect(dialog.getByText("输出 110（1/2 次）")).toBeVisible();
  expect(await dialog.locator(".environment-detail-scroll").evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true);
  await toggle.click();
  await expect(dialog.getByText("字幕翻译 · test-model")).toHaveCount(0);
});
