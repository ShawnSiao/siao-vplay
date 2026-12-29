/* Generated from Rust IPC schema. Run npm run contracts:generate. */

export interface AiServiceUsage {
  entries: UsageEntry[];
  [k: string]: unknown;
}
export interface UsageEntry {
  activity: string;
  attempts: number;
  cached: ReportedTokens;
  elapsedMs: number;
  failures: number;
  input: ReportedTokens;
  modelId: string;
  output: ReportedTokens;
  retries: number;
  [k: string]: unknown;
}
export interface ReportedTokens {
  reports: number;
  tokens: number;
  [k: string]: unknown;
}
