import { fireEvent, render, screen } from "@testing-library/react";
import { expect, type Mock } from "vitest";
import App from "./App";
import type { SubtitleVersion } from "./types";

export async function verifyTranslationTracks(
  mocks: Record<"listSubtitleVersions" | "prepareTranslationTask" | "startCodexTranslationTask", Mock>,
  source: SubtitleVersion,
  chinese: SubtitleVersion,
  command: (name: RegExp) => Promise<HTMLElement>,
) {
  const korean = {
    ...chinese, id: "korean", trackId: "korean-track", languageCode: "ko",
    segments: chinese.segments.map(segment => ({ ...segment, id: "korean-line", text: "내일 만나요." })),
  };
  mocks.listSubtitleVersions.mockResolvedValue([korean, source, chinese]);
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /继续播放/ }));
  await screen.findByRole("option", { name: "双语 · 한국어" });
  const selector = screen.getByRole("combobox", { name: "字幕显示" });
  fireEvent.change(selector, { target: { value: "bilingual:ko" } });
  expect(await screen.findByText("原文字幕与한국어翻译已就绪")).toBeInTheDocument();
  expect(selector).toHaveValue("bilingual:ko");
  mocks.listSubtitleVersions.mockResolvedValue([chinese, source, korean]);
  fireEvent.click(await command(/修正字幕/));
  expect(await screen.findByRole("textbox", { name: "한국어字幕" })).toHaveValue("내일 만나요.");
  fireEvent.click(screen.getByRole("button", { name: "返回观看" }));
  fireEvent.click(await command(/导出字幕与视频/));
  expect(await screen.findByRole("combobox", { name: "目标语言字幕版本" })).toHaveValue(korean.id);
  expect(screen.getByRole("checkbox")).not.toBeChecked();
  expect(mocks.prepareTranslationTask).not.toHaveBeenCalled();
  expect(mocks.startCodexTranslationTask).not.toHaveBeenCalled();
}
