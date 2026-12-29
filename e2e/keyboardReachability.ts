import { expect, type Locator, type Page } from "@playwright/test";

/** Verify the rendered native tab stops, including actions below long content. */
export async function verifyKeyboardReachability(page: Page, root: Locator) {
  const candidates = root.locator("button:visible:enabled, input:visible:enabled, textarea:visible:enabled, select:visible:enabled, a[href]:visible, summary:visible");
  const stops = await candidates.evaluateAll(elements => elements.flatMap((element, index) =>
    (element as HTMLElement).tabIndex >= 0 && !element.closest("[inert]") ? [index] : []));
  expect(stops.length).toBeGreaterThan(0);
  const reached = new Set<number>();
  await candidates.nth(stops[0]).focus();
  for (let step = 0; step < stops.length * 4 + 20; step++) {
    const active = await candidates.evaluateAll(elements => elements.findIndex(element => element === document.activeElement));
    if (stops.includes(active)) {
      reached.add(active);
      await expect(candidates.nth(active)).toBeInViewport();
    }
    if (reached.size === stops.length) break;
    await page.keyboard.press("Tab");
  }
  const missing: string[] = [];
  for (const index of stops) {
    if (!reached.has(index)) missing.push(await candidates.nth(index).evaluate(element => element.getAttribute("aria-label") || element.textContent || element.tagName));
  }
  expect(missing, "every rendered native tab stop must be reachable").toEqual([]);
}
