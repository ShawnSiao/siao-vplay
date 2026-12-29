import type { SubtitleVersion } from "../types";
import { resolveTranslationTracks } from "../features/playback/useTranslationTracks";
import { subtitleMetadata, type SubtitleVersionMetadata } from "../lib/subtitleMetadata";

// Adapt existing test catalogs; production reads use the bounded native command.
export async function readMockSubtitlePage(read: (projectId: string) => Promise<SubtitleVersionMetadata[]>, projectId: string, offset: number) {
  const items = await read(projectId);
  return { projectId, offset, totalCount: items.length, nextOffset: offset + 24 < items.length ? offset + 24 : null,
    snapshotToken: "a".repeat(64), items: items.slice(offset, offset + 24), currentVersions: items.filter(item => item.isCurrent) };
}

export function readMockPlaybackSubtitles(read: (project: string, history: boolean) => Promise<SubtitleVersion[]>) {
  return async (id: string, language: string, knownOriginalId?: string) => {
    const all = (await read(id, false)).filter(v => v.isCurrent);
    const { current } = resolveTranslationTracks(all, language);
    return {
      inventory: all.map(subtitleMetadata),
      versions: all.filter(v => v === current || (v.role === "original" && v.id !== knownOriginalId)),
    };
  };
}
