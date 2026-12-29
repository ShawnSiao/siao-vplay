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

export function preferredLanguage(projectId: string) {
  return readPreference(languagePreference(projectId));
}

type Track = Pick<SubtitleVersion, "id" | "projectId" | "languageCode" | "role" | "isCurrent">;

export function resolveTranslationTracks<T extends Track>(versions: T[], language: string) {
  const tracks = new Map<string, T>();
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

export function useTranslationTracks(
  projectId: string | undefined, versions: SubtitleVersion[], inventory: Track[] = versions,
) {
  const [selection, setSelection] = useState<{ projectId: string; language: string }>();
  const saved = useMemo(() => projectId && preferredLanguage(projectId), [projectId]);
  const preferred = selection && selection.projectId === projectId ? selection.language : saved ?? "zh-cn";
  const selected = resolveTranslationTracks(inventory.filter(v => v.projectId === projectId), preferred);
  const { languages } = selected;
  const loaded = (track: Track | null) => track
    ? versions.find(v => v.id === track.id && v.projectId === projectId && v.isCurrent) ?? null
    : null;
  const current = loaded(selected.current);
  function selectLanguage(language: string, onReady?: () => void) {
    if (!projectId || !languages.includes(language)) return;
    setSelection({ projectId, language });
    savePreference(languagePreference(projectId), language);
    onReady?.();
  }
  return { current, chinese: loaded(selected.chinese), languages, selectLanguage, language: current?.languageCode ?? preferred };
}

export type TranslationTracks = ReturnType<typeof useTranslationTracks> & {
  pending?: string;
  cancelSelection?: () => void;
};
export type TranslationSelector = Pick<TranslationTracks, "languages" | "current" | "selectLanguage" | "pending" | "cancelSelection">;
