import { revisionTrack } from "../../test/revisionTrack";
import { fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SubtitleRevisionDialog } from "../../components/SubtitleRevisionDialog";
import type { Project, SubtitleVersion } from "../../types";
import { useSubtitleRevisionController } from "./useSubtitleRevisionController";

const revise = vi.hoisted(() => vi.fn());
vi.mock("../../lib/desktop", () => ({ reviseSubtitleVersion: revise, commandError: (error: Error) => error }));

function track(role: SubtitleVersion["role"], length: number) {
  return revisionTrack(role, length, "ja");
}

function props(versions: SubtitleVersion[], positionMs: number) {
  return {
    project: { id: "p", revision: 1, playbackState: { positionMs } } as Project, versions,
    onClose: vi.fn(), onVersionCreated: vi.fn().mockResolvedValue(undefined), onRetranslate: vi.fn(),
  };
}

describe("revision segment navigation", () => {
  it.each([[0, 1], [2000, 2], [2500, 2], [2999, 2], [3000, 3], [5000, 3]])(
    "anchors playback at %i ms to sentence %i",
    (time, expected) => {
      const input = props([track("original", 3)], time);
      const { result } = renderHook(() => useSubtitleRevisionController(input));
      expect(result.current.activeSegment?.ordinal).toBe(expected);
    },
  );

  it("bounds a 10,000-line list and avoids rescanning or rerendering rows while typing a draft", () => {
    const version = track("original", 10_000);
    const readHidden = vi.fn(() => "original 200");
    const readVisible = vi.fn(() => "original 1");
    Object.defineProperty(version.segments[199], "text", { get: readHidden });
    Object.defineProperty(version.segments[0], "text", { get: readVisible });
    render(<SubtitleRevisionDialog {...props([version], 9_599_750)} />);
    const rows = () => document.querySelectorAll(".revision-segment-list > div");
    expect(rows()).toHaveLength(24);
    expect(screen.getByRole("button", { name: /original 9599$/ })).toHaveAttribute("aria-current", "true");
    expect(screen.getByText("02:39:59.000–02:39:59.500")).toBeVisible();
    expect(readHidden).not.toHaveBeenCalled();
    const search = screen.getByPlaceholderText("输入台词或序号");
    fireEvent.change(search, { target: { value: "ORIGINAL" } });
    expect(screen.getByRole("button", { name: "上一页" })).toBeDisabled();
    expect(readHidden).toHaveBeenCalled();
    expect(readVisible).toHaveBeenCalled();
    readHidden.mockClear();
    readVisible.mockClear();
    fireEvent.change(screen.getByRole("textbox", { name: "原文字幕" }), { target: { value: "草稿" } });
    expect(readHidden).not.toHaveBeenCalled();
    expect(readVisible).not.toHaveBeenCalled();
    fireEvent.change(search, { target: { value: "找不到" } });
    expect(screen.getByText("未找到匹配的字幕。")).toBeVisible();
    fireEvent.change(search, { target: { value: "10000" } });
    expect(rows()).toHaveLength(1);
    fireEvent.click(screen.getByText("original 10000"));
    fireEvent.change(search, { target: { value: "" } });
    expect(screen.getByRole("button", { name: "下一页" })).toBeDisabled();
    expect(screen.getByRole("button", { name: /original 10000$/ })).toHaveAttribute("aria-current", "true");
  });

  it("follows source references across tracks and keeps drafts, even when the times differ", async () => {
    const translated = track("translation", 60);
    translated.segments[25].sourceSegmentId = "original-56";
    translated.segments[55].sourceSegmentId = "original-26";
    const input = props([track("original", 60), translated], 26_200);
    render(<SubtitleRevisionDialog {...input} />);
    const editor = () => screen.getByRole("textbox", { name: "日本語字幕" });
    fireEvent.change(editor(), { target: { value: "下書き" } });
    fireEvent.click(screen.getByRole("tab", { name: /原文字幕/ }));
    expect(screen.getByRole("button", { name: /original 56$/ })).toHaveAttribute("aria-current", "true");
    fireEvent.click(screen.getByRole("tab", { name: /日本語/ }));
    expect(editor()).toHaveValue("下書き");
    const saved = { ...translated, id: "v2", versionNumber: 2, projectRevision: 2,
      segments: translated.segments.map(item => item.ordinal === 26 ? { ...item, text: "下書き", id: "saved" } : item) };
    revise.mockResolvedValueOnce(saved);
    fireEvent.click(screen.getByRole("button", { name: "保存为新版本" }));
    await waitFor(() => expect(input.onVersionCreated).toHaveBeenCalledWith(saved, "已保存日本語 字幕修正。"));
    expect(screen.getByRole("button", { name: /下書き/ })).toHaveAttribute("aria-current", "true");
  });

  it("sends only current source IDs after selecting across pages, changing tracks and saving", async () => {
    const original = track("original", 25);
    const input = props([original, track("translation", 25)], 1000);
    render(<SubtitleRevisionDialog {...input} />);
    const sourceTab = () => screen.getByRole("tab", { name: /原文字幕/ });
    fireEvent.click(sourceTab());
    fireEvent.click(screen.getByLabelText("选择第 1 条字幕重译"));
    fireEvent.click(screen.getByRole("button", { name: "下一页" }));
    fireEvent.click(screen.getByLabelText("选择第 25 条字幕重译"));
    fireEvent.click(screen.getByText("original 25"));
    fireEvent.click(screen.getByRole("tab", { name: /日本語/ }));
    fireEvent.click(sourceTab());
    expect(screen.getByLabelText("选择第 25 条字幕重译")).toBeChecked();
    fireEvent.change(screen.getByRole("textbox", { name: "原文字幕" }), { target: { value: "修正" } });
    revise.mockResolvedValueOnce({ ...original, id: "v2", versionNumber: 2, projectRevision: 2,
      segments: original.segments.map(item => ({ ...item, id: `new-${item.ordinal}`, text: item.ordinal === 25 ? "修正" : item.text })) });
    fireEvent.click(screen.getByRole("button", { name: "保存为新版本" }));
    await screen.findByText(/已保存为版本 2/);
    expect(screen.getByText("已选 2 条")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "重新翻译选中字幕" }));
    expect(input.onRetranslate).toHaveBeenCalledWith(["new-1", "new-25"]);
  });
});
