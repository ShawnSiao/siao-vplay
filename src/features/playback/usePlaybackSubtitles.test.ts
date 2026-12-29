import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { createPlayerSubtitleFixtures } from "../../e2e/playerSubtitleFixtures";
import { readMockPlaybackSubtitles } from "../../test/subtitleHistoryPageMock";
import { usePlaybackSubtitles } from "./usePlaybackSubtitles";

const read = vi.hoisted(() => vi.fn());
vi.mock("../../lib/desktop", () => ({ getPlaybackSubtitles: read }));
const { originalSubtitle: source, translatedSubtitle: zh } = createPlayerSubtitleFixtures("p");
const ja = { ...zh, id: "japanese", trackId: "ja", languageCode: "ja" };
const load = readMockPlaybackSubtitles(async () => [source, ja, zh]);
const notify = vi.fn();

beforeEach(() => {
  localStorage.clear();
  notify.mockClear();
  read.mockReset().mockImplementation(load);
});

it("keeps the displayed track until the next one loads, and reads each at most once", async () => {
  const { result } = renderHook(() => usePlaybackSubtitles("p", false, notify));
  await act(() => result.current.read("p"));
  expect(result.current.versions).toEqual([source, zh]);
  expect(result.current.translationTracks.languages).toEqual(["ja", "zh-cn"]);
  const ready = vi.fn();
  let resolve!: (body: Awaited<ReturnType<typeof load>>) => void;
  read.mockReturnValueOnce(new Promise(done => { resolve = done; }));
  act(() => result.current.translationTracks.selectLanguage("ja", ready));
  expect(result.current.translationTracks.pending).toBe("ja");
  expect(result.current.translationTracks.current).toBe(zh);
  expect(ready).not.toHaveBeenCalled();
  expect(read).toHaveBeenLastCalledWith("p", "ja", source.id);
  await act(async () => resolve(await load("p", "ja", source.id)));
  expect(ready).toHaveBeenCalledOnce();
  expect(result.current.translationTracks.current).toBe(ja);
  act(() => result.current.translationTracks.selectLanguage("zh-cn"));
  act(() => result.current.translationTracks.selectLanguage("ja"));
  expect(read).toHaveBeenCalledTimes(2);
});

it("loads Chinese on demand for learning without changing the saved display language", async () => {
  const { result, rerender } = renderHook((need: boolean) => usePlaybackSubtitles("p", need, notify), { initialProps: false });
  await act(() => result.current.read("p"));
  await act(async () => result.current.translationTracks.selectLanguage("ja"));
  await act(() => result.current.read("p"));
  expect(read).toHaveBeenLastCalledWith("p", "ja");
  expect(result.current.translationTracks.chinese).toBeNull();
  rerender(true);
  await waitFor(() => expect(result.current.translationTracks.chinese).toBe(zh));
  expect(read).toHaveBeenLastCalledWith("p", "zh-cn", source.id);
  expect(result.current.translationTracks.current).toBe(ja);
  rerender(false);
  rerender(true);
  expect(read).toHaveBeenCalledTimes(4);
});

it("discards late reads after a different video starts and ignores cancelled display switches", async () => {
  const { result } = renderHook(() => usePlaybackSubtitles("p", false, notify));
  await act(() => result.current.read("p"));
  const ready = vi.fn();
  await act(async () => {
    result.current.translationTracks.selectLanguage("ja", ready);
    result.current.translationTracks.cancelSelection();
  });
  expect(ready).not.toHaveBeenCalled();
  expect(result.current.translationTracks.current).toBe(zh);
  await act(() => result.current.read("p"));
  await act(async () => {
    result.current.translationTracks.selectLanguage("ja", ready);
    result.current.replace([]);
  });
  expect(result.current.versions).toEqual([]);
  expect(ready).not.toHaveBeenCalled();
  expect(notify).not.toHaveBeenCalled();
});

it("recovers failed initial and on-demand reads without overwriting a working preference", async () => {
  const { result } = renderHook(() => usePlaybackSubtitles("p", false, notify));
  read.mockRejectedValueOnce(new Error("busy"));
  await act(() => result.current.read("p"));
  expect(result.current.status).toBe("failed");
  await act(() => result.current.read("p"));
  expect(result.current.status).toBeNull();
  read.mockRejectedValueOnce(new Error("busy"));
  await act(async () => result.current.translationTracks.selectLanguage("ja"));
  expect(result.current.translationTracks.current).toBe(zh);
  expect(result.current.translationTracks.pending).toBeUndefined();
  expect(localStorage.length).toBe(0);
  expect(notify).toHaveBeenCalledOnce();
  await act(async () => result.current.translationTracks.selectLanguage("ja"));
  expect(result.current.translationTracks.current).toBe(ja);
});
