import type { SubtitleVersion } from "../types";

export function revisionTrack(
  role: SubtitleVersion["role"],
  segmentCount = 2,
  language = "zh-cn",
  projectId = "p",
): SubtitleVersion {
  return {
    id: role, projectId, role, trackId: role, isCurrent: true, versionNumber: 1,
    createdAtMs: 1, languageCode: role === "original" ? "en" : language,
    mediaSha256: "a".repeat(64), sourceSha256: "b".repeat(64),
    parentVersionId: null, sourceTaskId: null, projectRevision: 1,
    sourceKind: "imported_file", sourceLabel: "Synthetic revision fixture", status: "ready",
    preflight: {
      status: "ready", segmentCount, errorCount: 0, warningCount: 0, issues: [],
      firstStartMs: 1000, lastEndMs: segmentCount * 1000 + 500,
      mediaDurationMs: (segmentCount + 1) * 1000, coverageRatio: segmentCount / (2 * (segmentCount + 1)),
    },
    segments: Array.from({ length: segmentCount }, (_, index) => {
      const n = index + 1;
      return {
        id: `${role}-${n}`, lineageId: `${role}-${n}`, text: `${role} ${n}`, ordinal: n,
        startMs: n * 1000, endMs: n * 1000 + 500, words: [], issueKind: null, confidence: null,
        sourceSegmentId: role === "translation" ? `original-${n}` : null,
      };
    }),
  };
}
