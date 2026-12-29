import type { SubtitleSegment, SubtitleVersion } from "../../types";
import { createSubtitleTimeIndex } from "./subtitleTimeIndex";
import { pairSubtitleSegments } from "./subtitleTranscriptModel";

type TranslationIndex = (positionMs: number, original: SubtitleSegment | null) => SubtitleSegment | null;

export function createTranslationIndex(
  original: SubtitleVersion | null,
  translation: SubtitleVersion | null,
  bilingual: boolean,
): TranslationIndex {
  if (!translation) return () => null;
  if (!bilingual || !original) return createSubtitleTimeIndex(translation.segments);

  const bySource = new Map<string, SubtitleSegment>();
  const standalone: SubtitleSegment[] = [];
  for (const pair of pairSubtitleSegments(original, translation)) {
    if (!pair.translation) continue;
    if (pair.original) bySource.set(pair.original.id, pair.translation);
    else standalone.push(pair.translation);
  }
  const standaloneAt = createSubtitleTimeIndex(standalone);
  return (positionMs, source) => source ? bySource.get(source.id) ?? null : standaloneAt(positionMs);
}
