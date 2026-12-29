import { useMemo, useState } from "react";
import { savePreference } from "../../lib/preferenceNotice";
import { readPreference, type PreferenceRecord } from "../../lib/preferenceRecord";
import type { SubtitleVersion } from "../../types";

function languagePreference(projectId: string): PreferenceRecord<string> {
  return {
    key: `siaovplay-preferences.translation-language.${projectId}`,
    fallback: "zh-cn",
    decode: value => typeof value === "string" && value.trim() ? value.toLowerCase() : undefined,
  };
}

export function resolveTranslationTracks(versions: SubtitleVersion[], language: string) {
  const tracks = new Map<string, SubtitleVersion>();
  for (const version of versions) {
    if (!version.isCurrent || version.role !== "translation") continue;
    const code = version.languageCode.toLowerCase();
    if (!tracks.has(code)) tracks.set(code, version);
  }
  const chinese = tracks.get("zh-cn") ?? null;
  const current = tracks.get(language.toLowerCase()) ?? chinese ?? tracks.values().next().value ?? null;
  return { current, chinese, languages: [...tracks.keys()] };
}

export function revisionTracks(versions: SubtitleVersion[], preferred: string) {
  const { current } = resolveTranslationTracks(versions, preferred);
  return versions.filter(version => version.role === "original" || version === current);
}

export function useTranslationTracks(projectId: string | undefined, versions: SubtitleVersion[]) {
  const [selection, setSelection] = useState<{ projectId: string; language: string }>();
  const saved = useMemo(() => projectId && readPreference(languagePreference(projectId)), [projectId]);
  const preferred = selection && selection.projectId === projectId ? selection.language : saved ?? "zh-cn";
  const tracks = resolveTranslationTracks(versions.filter(v => v.projectId === projectId), preferred);

  function selectLanguage(language: string) {
    if (!projectId || !tracks.languages.includes(language)) return;
    setSelection({ projectId, language });
    savePreference(languagePreference(projectId), language);
  }
  return { ...tracks, selectLanguage, language: tracks.current?.languageCode ?? preferred };
}

export type TranslationTracks = ReturnType<typeof useTranslationTracks>;
export type TranslationSelector = Pick<TranslationTracks, "languages" | "current" | "selectLanguage">;
