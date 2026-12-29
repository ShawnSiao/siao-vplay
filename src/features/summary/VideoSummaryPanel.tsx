import { useCodexDetection } from "../ai-tasks/useCodexDetection";
import { CodexDetectionNotice } from "../ai-tasks/CodexDetectionNotice";
import { useCallback, useState } from "react";
import { useSummaryHistory } from "./useSummaryHistory";
import { restrictedSummaryLabel, summaryHeader, withinProgress } from "./summaryVisibility";

import { commandError, getCodexRuntimeStatus } from "../../lib/desktop";
import type { SubtitleVersion } from "../../types";
import { useAiExecutionChoice } from "../ai-tasks/useAiExecutionChoice";
import type { PromptSelection } from "../analysis/types";
import {
  cancelSummaryTask,
  chooseSummaryExportDirectory,
  exportVideoSummary,
  getSummaryTask,
  getVideoSummary,
  openSummaryMaterials,
  prepareSummaryTask,
  previewSummaryDispatch,
  resumeSummaryTask,
  startSummaryTask,
} from "./gateway";
import { useSummaryPolling } from "./useSummaryPolling";
import { useSummaryCompletion } from "./useSummaryCompletion";
import { SummaryProgress } from "./SummaryProgress";
import { SummaryResultView } from "./SummaryResultView";
import { SummarySetup } from "./SummarySetup";
import { SummaryDispatchConfirm } from "./SummaryDispatchConfirm";
import type { SummaryDispatchPreview } from "./dispatchGateway";
import type {
  SummaryAnalysisMode,
  SummaryScope,
  SummaryTask,
  VideoSummary,
  VideoSummaryHeader,
} from "./types";

type VideoSummaryPanelProps = {
  projectId: string;
  playbackCutoffMs: number;
  durationMs: number | null;
  sourceVersion: SubtitleVersion | null;
  translationVersion: SubtitleVersion | null;
  onPrepareSubtitles: () => void;
  onJump?: (positionMs: number) => void;
  onPausePlayback?: () => void;
};

const restorableStatuses = new Set([
  "prepared",
  "awaiting_external_result",
  "queued",
  "running",
  "paused",
  "validating",
  "interrupted",
  "failed",
]);

export function VideoSummaryPanel({
  projectId,
  playbackCutoffMs,
  durationMs,
  sourceVersion,
  translationVersion,
  onPrepareSubtitles,
  onJump,
  onPausePlayback,
}: VideoSummaryPanelProps) {
  const execution = useAiExecutionChoice(true);
  const codexDetection = useCodexDetection(getCodexRuntimeStatus);
  const { runtime } = codexDetection;
  const [scope, setScope] = useState<SummaryScope>("current_progress");
  const [mode, setMode] = useState<SummaryAnalysisMode>("automatic");
  const [promptSelection, setPromptSelection] = useState<PromptSelection>({
    templateId: "builtin:summary:automatic",
    oneTimeRequirements: "",
  });
  const [spoilerConfirmed, setSpoilerConfirmed] = useState(false);
  const [task, setTask] = useState<SummaryTask | null>(null);
  const [selection, setSelection] = useState<{ item: VideoSummaryHeader; detail?: VideoSummary; approval?: { sourceId: string; spoilers: boolean } } | null>(null);
  const summary = selection?.detail;
  const restriction = (item: VideoSummaryHeader) => restrictedSummaryLabel(item, sourceVersion?.id, playbackCutoffMs);
  const approved = selection?.approval && selection.approval.sourceId === sourceVersion?.id &&
    (selection.approval.spoilers || withinProgress(selection.item, playbackCutoffMs));
  const warning = selection && !approved ? restriction(selection.item) : null;
  const [history, setHistory] = useState<VideoSummaryHeader[]>([]);
  const [operation, setOperation] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [exportNotice, setExportNotice] = useState<string | null>(null);
  const [confirmation, setConfirmation] = useState<{ preview: SummaryDispatchPreview; resume: boolean } | null>(null);

  const showError = useCallback((cause: unknown) => {
    setError(commandError(cause).message);
  }, []);

  const historyRead = useSummaryHistory(projectId, (tasks, summaries) => {
    setHistory(summaries);
    const activeTask = tasks.find((item) => restorableStatuses.has(item.status)) ?? null;
    setTask(activeTask);
    const visible = summaries.find(item => !restriction(item));
    setSelection(!activeTask && visible ? { item: visible } : null);
  });
  const loading = historyRead.loading;

  useSummaryPolling({ projectId, task, read: getSummaryTask, onTask: (next) => setTask((current) => {
    if (!current || current.id !== next.id || current.projectId !== next.projectId ||
      !["queued", "running", "validating"].includes(current.status)) return current;
    if (current.cancelRequested && !next.cancelRequested && ["queued", "running", "validating"].includes(next.status)) return current;
    return next;
  }), onError: showError });

  const completion = useSummaryCompletion({
    projectId, task: selection ? null : task, read: getVideoSummary,
    header: !warning && !summary ? selection?.item : undefined,
    onResult: (value) => {
      if (selection) {
        setSelection({ ...selection, detail: value });
        return;
      }
      const confirmedFull = scope === "full_video" && spoilerConfirmed && value.scope === "full_video";
      const item = summaryHeader(value);
      setSelection({ item, detail: value, approval: confirmedFull ? { sourceId: item.subtitleVersionId, spoilers: true } : undefined });
      setHistory((current) => [item, ...current.filter((entry) => entry.id !== item.id)]);
    },
  });

  const start = async () => {
    setOperation("start");
    setError(null);
    setExportNotice(null);
    try {
      const choice = await execution.preview();
      const prepared = await prepareSummaryTask({
        projectId,
        scope,
        playbackCutoffMs: scope === "current_progress" ? playbackCutoffMs : null,
        analysisMode: mode,
        executionKind: choice.execution.kind,
        promptSelection,
        visualMaterialAuthorized: choice.preview.framesEffective,
        subtitlesAuthorized: choice.preview.subtitles,
        spoilerConfirmed: scope === "full_video" && spoilerConfirmed,
        serviceConfigId: choice.preview.serviceConfigId,
        serviceRevision: choice.preview.serviceRevision,
        providerId: choice.preview.providerId,
        modelId: choice.preview.modelId,
      });
      setSelection(null);
      setTask(prepared);
      setConfirmation({ preview: await previewSummaryDispatch(prepared.id), resume: false });
    } catch (cause) {
      showError(cause);
    } finally {
      setOperation(null);
    }
  };

  const cancel = async () => {
    if (!task) return;
    setOperation("cancel");
    setError(null);
    try {
      setTask(await cancelSummaryTask(task.id));
    } catch (cause) {
      showError(cause);
    } finally {
      setOperation(null);
    }
  };

  const resume = async () => {
    if (!task) return;
    setOperation("resume");
    setError(null);
    try {
      setConfirmation({ preview: await previewSummaryDispatch(task.id), resume: true });
    } catch (cause) {
      showError(cause);
    } finally {
      setOperation(null);
    }
  };

  const confirmDispatch = async () => {
    if (!confirmation) return;
    setOperation("confirm");
    setError(null);
    try {
      const run = confirmation.resume ? resumeSummaryTask : startSummaryTask;
      setTask(await run(confirmation.preview.taskId, confirmation.preview.confirmationSha256));
    } catch (cause) {
      showError(cause);
    } finally {
      setConfirmation(null);
      setOperation(null);
    }
  };

  const exportReport = async () => {
    if (!summary) return;
    setOperation("export");
    setError(null);
    setExportNotice(null);
    try {
      const directory = await chooseSummaryExportDirectory();
      if (!directory) return;
      const exported = await exportVideoSummary(summary.id, directory);
      setExportNotice(`报告已保存：${exported.directory}（${exported.assetCount} 张图片）`);
    } catch (cause) {
      showError(cause);
    } finally {
      setOperation(null);
    }
  };

  const newSummary = () => {
    setConfirmation(null);
    setTask(null);
    setSelection(null);
    setError(null);
    setExportNotice(null);
    setScope("current_progress");
    setSpoilerConfirmed(false);
  };

  if (loading) return <div className="understanding-loading" role="status"><span className="spinner" />正在读取视频总结</div>;
  if (historyRead.error) return <div className="understanding-error" role="alert">
    <p>{historyRead.error}</p>
    <button className="button quiet small" type="button" onClick={historyRead.retry}>重新读取总结记录</button>
  </div>;
  if (!sourceVersion) return <div className="understanding-empty"><strong>需要先准备原文字幕</strong><p>视频总结只分析真实字幕和授权画面。</p><button className="button primary small" type="button" onClick={onPrepareSubtitles}>生成或导入原文字幕</button></div>;

  return (
    <div className="video-summary-panel">
      <CodexDetectionNotice {...codexDetection} />
      {history.length > 0 ? (
        <label className="summary-history-select">
          <span>历史结果</span>
          <select
            aria-label="视频总结历史结果"
            value={selection?.item.id ?? "new"}
            disabled={operation !== null || confirmation !== null}
            onChange={(event) => {
              const selected = history.find((item) => item.id === event.currentTarget.value) ?? null;
              newSummary();
              if (selected) setSelection({ item: selected });
            }}
          >
            <option value="new">新建总结</option>
            {history.map((item) => <option key={item.id} value={item.id}>{restriction(item) ?? item.title}</option>)}
          </select>
        </label>
      ) : null}
      {completion.error ? <div className="understanding-error" role="alert">
        {commandError(completion.error).message}
        <button className="button small" type="button" onClick={completion.retry}>重新读取总结</button>
      </div> : null}
      {error ? <div className="understanding-error" role="alert">{error}</div> : null}
      {confirmation ? <SummaryDispatchConfirm preview={confirmation.preview} busy={operation !== null}
        onConfirm={() => void confirmDispatch()} onBack={() => setConfirmation(null)} /> : selection && warning ? (
        <section className="summary-setup">
          <header className="summary-intro"><h2>查看历史总结</h2><p>{warning}</p></header>
          <div className="summary-task-actions">
            <button type="button" className="button quiet" onClick={newSummary}>新建总结</button>
            <button type="button" className="button primary" onClick={() => setSelection({
              ...selection, approval: { sourceId: sourceVersion.id, spoilers: !withinProgress(selection.item, playbackCutoffMs) },
            })}>确认查看总结</button>
          </div>
        </section>
      ) : summary ? (
        <SummaryResultView summary={summary} exporting={operation === "export"} exportNotice={exportNotice} onExport={() => void exportReport()} onNewSummary={newSummary} onJump={onJump} onPausePlayback={onPausePlayback} />
      ) : selection ? (
        completion.error ? null : <div className="understanding-loading" role="status"><span className="spinner" />正在读取总结正文</div>
      ) : task ? (
        <SummaryProgress task={task} busy={operation !== null} onCancel={() => void cancel()} onResume={() => void resume()} onOpenMaterials={() => void openSummaryMaterials(task.id).catch(showError)} />
      ) : (
        <SummarySetup
          playbackCutoffMs={playbackCutoffMs}
          durationMs={durationMs}
          scope={scope}
          mode={mode}
          promptSelection={promptSelection}
          spoilerConfirmed={spoilerConfirmed}
          busy={operation !== null}
          runtime={runtime}
          execution={execution}
          translationAvailable={Boolean(translationVersion)}
          onScopeChange={(next) => { setScope(next); if (next === "current_progress") setSpoilerConfirmed(false); }}
          onModeChange={setMode}
          onPromptChange={setPromptSelection}
          onSpoilerConfirmedChange={setSpoilerConfirmed}
          onError={showError}
          onStart={() => void start()}
        />
      )}
    </div>
  );
}
