import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { createPlayerSubtitleFixtures } from "../../e2e/playerSubtitleFixtures";
import { resolveTranslationTracks, revisionTracks, useTranslationTracks } from "./useTranslationTracks";

const { originalSubtitle: original, translatedSubtitle: chinese } = createPlayerSubtitleFixtures("one");
const japanese = { ...chinese, id: "japanese", trackId: "ja", languageCode: "ja" };
const history = { ...japanese, id: "old", isCurrent: false };

afterEach(() => localStorage.clear());

it("chooses the same current version for playback, revision and delivery regardless of list order", () => {
  for (const tracks of [[history, japanese, chinese, original], [original, chinese, japanese, history]]) {
    expect(resolveTranslationTracks(tracks, "UNKNOWN").current).toBe(chinese);
    expect(resolveTranslationTracks(tracks, "JA")).toMatchObject({ current: japanese, chinese });
    expect(revisionTracks(tracks, "ja")).toEqual(expect.arrayContaining([japanese, original]));
    expect(revisionTracks(tracks, "ja")).toHaveLength(2);
  }
  expect(resolveTranslationTracks([japanese], "zh-cn").current).toBe(japanese);
  expect(resolveTranslationTracks([history, original], "ja").current).toBeNull();
});

it("restores a per-project selection after reopening and falls back if its track is no longer available", () => {
  const tracks = [japanese, chinese, { ...chinese, projectId: "two" }];
  const first = renderHook(() => useTranslationTracks("one", tracks));
  expect(first.result.current.current).toBe(chinese);
  act(() => first.result.current.selectLanguage("ja"));
  expect(first.result.current.current).toBe(japanese);
  first.unmount();
  const next = renderHook(({ project, versions }) => useTranslationTracks(project, versions), {
    initialProps: { project: "one", versions: [...tracks].reverse() },
  });
  expect(next.result.current.current).toBe(japanese);
  expect(next.result.current.chinese).toBe(chinese);
  next.rerender({ project: "one", versions: [chinese] });
  expect(next.result.current.current).toBe(chinese);
  next.rerender({ project: "two", versions: tracks });
  expect(next.result.current.current?.projectId).toBe("two");
  expect(next.result.current.languages).toEqual(["zh-cn"]);
});
