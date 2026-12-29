import { useCallback, useEffect, useRef, useState } from "react";
import { getPlaybackSubtitles } from "../../lib/desktop";
import type { PlaybackSubtitles } from "../../lib/subtitleGateway";
import { subtitleMetadata } from "../../lib/subtitleMetadata";
import type { SubtitleVersion } from "../../types";
import { mergeCurrentSubtitleVersion } from "./currentSubtitleVersions";
import { preferredLanguage, useTranslationTracks } from "./useTranslationTracks";

const empty: PlaybackSubtitles = { inventory: [], versions: [] };

export function usePlaybackSubtitles(
  projectId: string | undefined,
  needChinese: boolean,
  notify: (message: string) => void,
) {
  const [{ inventory, versions }, setState] = useState(empty);
  const [status, setStatus] = useState<"loading" | "failed" | null>(null);
  const [pending, setPending] = useState<string>();
  const generation = useRef(0);
  const selection = useRef(0);
  const requests = useRef(new Map<string, Promise<boolean>>());
  const invalidate = useCallback(() => {
    generation.current++;
    selection.current++;
    requests.current.clear();
    setStatus(null);
    setPending(undefined);
  }, []);
  const replace = useCallback((bodies: SubtitleVersion[]) => {
    invalidate();
    setState({ inventory: bodies.map(subtitleMetadata), versions: bodies });
  }, [invalidate]);
  const merge = useCallback((version: SubtitleVersion) => {
    invalidate();
    setState(current => {
      const bodies = mergeCurrentSubtitleVersion(current.versions, version);
      if (bodies === current.versions) return current;
      return {
        versions: bodies,
        inventory: [subtitleMetadata(version), ...current.inventory.filter(v => v.trackId !== version.trackId)],
      };
    });
  }, [invalidate]);
  const read = useCallback(async (id: string, language = preferredLanguage(id)) => {
    invalidate();
    const token = generation.current;
    setStatus("loading");
    try {
      const result = await getPlaybackSubtitles(id, language);
      if (token !== generation.current) return;
      setState(result);
      setStatus(null);
    } catch {
      if (token === generation.current) setStatus("failed");
    }
  }, [invalidate]);

  const original = versions.find(v => v.role === "original" && v.isCurrent) ?? null;
  const tracks = useTranslationTracks(projectId, versions, inventory);
  const ensure = useCallback((language: string) => {
    const target = inventory.find(v => v.role === "translation" && v.languageCode.toLowerCase() === language);
    if (!projectId || !target || target.projectId !== projectId) return Promise.resolve(false);
    const token = generation.current;
    const cached = requests.current.get(target.id);
    if (cached) return cached;
    const request = getPlaybackSubtitles(projectId, language, original?.id).then(result => {
      if (generation.current !== token) return false;
      const body = result.versions.find(v => v.id === target.id);
      if (!body) throw new Error("字幕版本已变化");
      setState(current => ({ ...current, versions: mergeCurrentSubtitleVersion(current.versions, body) }));
      return true;
    }).catch(() => {
      if (generation.current === token) notify("译文读取失败，请重试。");
      return false;
    }).finally(() => {
      if (generation.current === token) requests.current.delete(target.id);
    });
    requests.current.set(target.id, request);
    return request;
  }, [inventory, notify, original?.id, projectId]);

  const missingChinese = !tracks.chinese && tracks.languages.includes("zh-cn");
  useEffect(() => {
    if (needChinese && missingChinese) void ensure("zh-cn");
  }, [ensure, missingChinese, needChinese]);

  function selectLanguage(language: string, onReady?: () => void) {
    const intent = ++selection.current;
    const apply = () => {
      tracks.selectLanguage(language);
      onReady?.();
    };
    if (versions.some(v => v.role === "translation" && v.languageCode.toLowerCase() === language)) {
      setPending(undefined);
      apply();
      return;
    }
    setPending(language);
    void ensure(language).then(loaded => {
      if (intent !== selection.current) return;
      setPending(undefined);
      if (loaded) apply();
    });
  }

  return {
    read, replace, merge, versions, original, status, inventory,
    translationTracks: { ...tracks, selectLanguage, pending, cancelSelection: () => {
      selection.current++;
      setPending(undefined);
    } },
  };
}
