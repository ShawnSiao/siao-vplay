import { formatDuration } from "../../lib/format";
import type { VideoSummary, VideoSummaryHeader } from "./types";

export function summaryHeader(summary: VideoSummary): VideoSummaryHeader {
  const { id, taskId, projectId, scope, subtitleVersionId, playbackCutoffMs, materialManifestSha256 } = summary;
  return { id, taskId, projectId, scope, subtitleVersionId, playbackCutoffMs, materialManifestSha256, title: summary.result.title };
}

export function withinProgress(summary: VideoSummaryHeader, playbackMs: number) {
  return summary.scope === "current_progress" && summary.playbackCutoffMs !== null && summary.playbackCutoffMs <= playbackMs;
}

export function restrictedSummaryLabel(
  summary: VideoSummaryHeader,
  sourceId: string | undefined,
  playbackMs: number,
): string | null {
  const { scope, subtitleVersionId, playbackCutoffMs: cutoff } = summary;
  const otherVersion = subtitleVersionId !== sourceId;
  const spoilers = !withinProgress(summary, playbackMs);
  if (!spoilers && !otherVersion) return null;

  const range = scope === "full_video" ? "完整视频" : cutoff === null ? "进度未知" : `截至 ${formatDuration(cutoff)}`;
  return [range, otherVersion && "其他字幕版本", spoilers && "可能含后续内容"].filter(Boolean).join(" · ");
}
