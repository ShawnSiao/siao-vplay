/* Generated from Rust IPC schema. Run npm run contracts:generate. */

export type AnalysisScope = "current_progress" | "full_video";

export interface VideoSummaryHeader {
  id: string;
  materialManifestSha256: string;
  playbackCutoffMs: number | null;
  projectId: string;
  scope: AnalysisScope;
  subtitleVersionId: string;
  taskId: string;
  title: string;
  [k: string]: unknown;
}
