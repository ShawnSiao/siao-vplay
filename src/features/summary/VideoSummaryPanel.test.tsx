import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SubtitleVersion } from "../../types";
import { createSummaryFixtures } from "../../test-fixtures/summary";

const gateway = vi.hoisted(() => ({
  getVideoSummary: vi.fn(),
  getSummaryTask: vi.fn(),
  listSummaryTasks: vi.fn(),
  listVideoSummaries: vi.fn(),
  prepareSummaryTask: vi.fn(),
  startSummaryTask: vi.fn(),
  resumeSummaryTask: vi.fn(),
  cancelSummaryTask: vi.fn(),
  previewSummaryDispatch: vi.fn(),
  chooseSummaryExportDirectory: vi.fn(),
  exportVideoSummary: vi.fn(),
}));

vi.mock("./gateway", () => ({
  ...gateway,
  openSummaryMaterials: vi.fn(),
}));
vi.mock("../../lib/desktop", () => ({
  commandError: (cause: unknown) => ({ message: cause instanceof Error ? cause.message : String(cause) }),
  getCodexRuntimeStatus: vi.fn().mockResolvedValue({ available: true, authenticated: true, supported: true, version: "test", authMode: "chatgpt", minimumVersion: "1", errorCode: null, errorMessage: null }),
}));
vi.mock("../ai-tasks/useAiExecutionChoice", () => ({
  useAiExecutionChoice: () => ({
    settings: null, services: [], service: null, kind: "codex", serviceId: null,
    modelId: "", frames: true, loading: false, error: null,
    execution: { kind: "codex" },
    authorization: { subtitles: true, currentQuestion: true, frames: true, serviceRevision: null },
    setKind: vi.fn(), selectService: vi.fn(), setModelId: vi.fn(), setFrames: vi.fn(),
    preview: vi.fn().mockResolvedValue({
      execution: { kind: "codex" },
      authorization: { subtitles: true, currentQuestion: true, frames: true, serviceRevision: null },
      preview: { executionKind: "codex", serviceConfigId: null, providerId: null, displayName: "本机 Codex", modelId: null, subtitles: true, currentQuestion: true, framesRequested: true, framesEffective: true, serviceRevision: null },
    }),
  }),
}));
vi.mock("../analysis/gateway", () => ({
  listAnalysisPromptTemplates: vi.fn().mockResolvedValue([{ id: "builtin:summary:automatic", taskType: "summary", baseTemplateId: "builtin:summary:automatic", name: "自动判断", customRequirements: "", isBuiltin: true, createdAtMs: 1, updatedAtMs: 1 }]),
  saveAnalysisPromptTemplate: vi.fn(),
  deleteAnalysisPromptTemplate: vi.fn(),
}));

import { summaryHeader } from "./summaryVisibility";
import { VideoSummaryPanel } from "./VideoSummaryPanel";
import { getCodexRuntimeStatus } from "../../lib/desktop";

describe("VideoSummaryPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    gateway.listSummaryTasks.mockResolvedValue([]);
    gateway.listVideoSummaries.mockResolvedValue([]);
    const { task } = createSummaryFixtures();
    gateway.prepareSummaryTask.mockResolvedValue({ ...task, status: "prepared" });
    gateway.startSummaryTask.mockResolvedValue(task);
    gateway.previewSummaryDispatch.mockResolvedValue({
      taskId: task.id, confirmationSha256: "confirmed-hash", executionKind: "codex",
      receiver: "OpenAI（经本机 Codex）", endpoint: null, model: "Codex 默认模型",
      scope: "current_progress", playbackCutoffMs: 1_600_000,
      subtitleVersionId: "subtitle-1", subtitleVersionNumber: 3, subtitleRole: "original",
      subtitleLanguage: "en", segmentCount: 120, firstStartMs: 0, lastEndMs: 1_602_000,
      promptTemplate: "自动判断", oneTimeRequirements: "", frames: [],
    });
  });

  it("prepares and starts a background task with the confirmed material scope", async () => {
    render(
      <VideoSummaryPanel
        projectId="project-1"
        playbackCutoffMs={1_600_000}
        durationMs={5_200_000}
        sourceVersion={{ id: "subtitle-1" } as SubtitleVersion}
        translationVersion={null}
        onPrepareSubtitles={vi.fn()}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "准备并查看发送清单" }));
    await waitFor(() => expect(gateway.prepareSummaryTask).toHaveBeenCalledWith(expect.objectContaining({
      scope: "current_progress",
      playbackCutoffMs: 1_600_000,
      executionKind: "codex",
      subtitlesAuthorized: true,
      visualMaterialAuthorized: true,
    })));
    expect(gateway.startSummaryTask).not.toHaveBeenCalled();
    expect(await screen.findByText("OpenAI（经本机 Codex）")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "确认发送并开始" }));
    await waitFor(() => expect(gateway.startSummaryTask).toHaveBeenCalledWith("summary-task-1", "confirmed-hash"));
    expect(await screen.findByText("已完成 3 / 7 段")).toBeInTheDocument();
  });

  it("restores a failed task with an explicit retry action", async () => {
    vi.mocked(getCodexRuntimeStatus).mockRejectedValueOnce(new Error("detection unavailable"));
    const { task } = createSummaryFixtures();
    gateway.listSummaryTasks.mockResolvedValue([{ ...task, status: "failed", errorMessage: "连接中断" }]);
    gateway.resumeSummaryTask.mockResolvedValue(task);
    render(<VideoSummaryPanel projectId="project-1" playbackCutoffMs={1_000} durationMs={5_000}
      sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "继续总结" }));
    fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
    await waitFor(() => expect(gateway.resumeSummaryTask).toHaveBeenCalledWith(task.id, "confirmed-hash"));
  });

  it("retries failed history reading without preparing or starting a summary", async () => {
    gateway.listSummaryTasks.mockRejectedValueOnce(new Error("history unavailable")).mockResolvedValue([]);
    render(<VideoSummaryPanel projectId="project-1" playbackCutoffMs={1_000} durationMs={5_000}
      sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
    expect(await screen.findByText("history unavailable")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "准备并查看发送清单" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "重新读取总结记录" }));
    expect(await screen.findByRole("button", { name: "准备并查看发送清单" })).toBeEnabled();
    expect(gateway.listSummaryTasks).toHaveBeenCalledTimes(2);
    expect(gateway.prepareSummaryTask).not.toHaveBeenCalled();
    expect(gateway.startSummaryTask).not.toHaveBeenCalled();
  });

  it("ignores a previous video's delayed history failure", async () => {
    let rejectOld!: (error: Error) => void;
    gateway.listSummaryTasks.mockReturnValueOnce(new Promise((_, reject) => { rejectOld = reject; })).mockResolvedValue([]);
    const props = { playbackCutoffMs: 1000, durationMs: 5000, sourceVersion: { id: "subtitle-1" } as SubtitleVersion,
      translationVersion: null, onPrepareSubtitles: vi.fn() };
    const { rerender } = render(<VideoSummaryPanel {...props} projectId="project-1" />);
    rerender(<VideoSummaryPanel {...props} projectId="project-2" />);
    await screen.findByRole("button", { name: "准备并查看发送清单" });
    await act(async () => rejectOld(new Error("old history failure")));
    expect(screen.queryByText("old history failure")).not.toBeInTheDocument();
  });

  it("hides previous history while the next video's records are still pending", async () => {
    const { summary } = createSummaryFixtures();
    gateway.listVideoSummaries.mockResolvedValueOnce([summaryHeader(summary)]).mockResolvedValue([]);
    let finishNext!: (tasks: []) => void;
    gateway.listSummaryTasks.mockResolvedValueOnce([]).mockReturnValueOnce(new Promise(resolve => { finishNext = resolve; }));
    const props = { playbackCutoffMs: 1000, durationMs: 5000, sourceVersion: { id: "subtitle-1" } as SubtitleVersion,
      translationVersion: null, onPrepareSubtitles: vi.fn() };
    const { rerender } = render(<VideoSummaryPanel {...props} projectId="project-1" />);
    await screen.findByLabelText("视频总结历史结果");
    rerender(<VideoSummaryPanel {...props} projectId="project-2" />);
    expect(screen.getByText("正在读取视频总结")).toBeInTheDocument();
    expect(screen.queryByLabelText("视频总结历史结果")).not.toBeInTheDocument();
    await act(async () => finishNext([]));
    expect(await screen.findByRole("button", { name: "准备并查看发送清单" })).toBeEnabled();
  });

  const historyProps = { projectId: "project-1", playbackCutoffMs: 15_000, durationMs: 120_000,
    sourceVersion: { id: "subtitle-1" } as SubtitleVersion, translationVersion: null, onPrepareSubtitles: vi.fn() };

  it("restores only the newest eligible result and never exposes future or other-version titles", async () => {
    const { summary } = createSummaryFixtures(100_000);
    const { summary: eligible } = createSummaryFixtures(15_000);
    const past = { ...eligible, id: "past", result: { ...eligible.result, title: "范围内", overview: "早期内容" } };
    const other = { ...past, id: "other", subtitleVersionId: "old", result: { ...past.result, title: "旧版标题" } };
    const { summary: earlier } = createSummaryFixtures(10_000);
    const older = { ...earlier, id: "older", result: { ...earlier.result, title: "更早" } };
    gateway.listVideoSummaries.mockResolvedValue([summary, other, past, older].map(summaryHeader));
    gateway.getVideoSummary.mockResolvedValue(past);
    const { rerender } = render(<VideoSummaryPanel {...historyProps} />);
    expect(await screen.findByRole("heading", { name: past.result.title })).toBeInTheDocument();
    expect(gateway.getVideoSummary).toHaveBeenCalledExactlyOnceWith(past.id);
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(summary.result.overview)).not.toBeInTheDocument();
    expect(screen.queryByText(other.result.title)).not.toBeInTheDocument();
    expect(screen.getByRole("option", { name: /01:40.*后续/ })).toBeInTheDocument();
    rerender(<VideoSummaryPanel {...historyProps} playbackCutoffMs={14_999} />);
    expect(screen.queryByText(past.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(past.result.overview)).not.toBeInTheDocument();
    rerender(<VideoSummaryPanel {...historyProps} sourceVersion={{ id: "new" } as SubtitleVersion} />);
    expect(screen.queryByText(past.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(past.result.overview)).not.toBeInTheDocument();
    expect(gateway.listVideoSummaries).toHaveBeenCalledTimes(1);
  });

  it("does not treat a version confirmation as spoiler consent after rewinding", async () => {
    const { summary } = createSummaryFixtures(15_000, "old");
    gateway.listVideoSummaries.mockResolvedValue([summaryHeader(summary)]);
    gateway.getVideoSummary.mockResolvedValue(summary);
    const { rerender } = render(<VideoSummaryPanel {...historyProps} />);
    const history = await screen.findByLabelText("视频总结历史结果");
    fireEvent.change(history, { target: { value: summary.id } });
    expect(screen.getByRole("option", { name: "截至 00:15 · 其他字幕版本" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "确认查看总结" }));
    expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
    rerender(<VideoSummaryPanel {...historyProps} playbackCutoffMs={14_999} />);
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(summary.result.overview)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /保存.*Markdown/ })).not.toBeInTheDocument();
    expect(screen.getByRole("option", { name: /可能含后续内容/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "确认查看总结" }));
    expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /保存.*Markdown/ })).toBeInTheDocument();
  });

  it("requires explicit viewing for a full-video history and scopes that grant to one result", async () => {
    const { summary } = createSummaryFixtures();
    const full = { ...summary, scope: "full_video" as const, playbackCutoffMs: null };
    gateway.listVideoSummaries.mockResolvedValue([summaryHeader(full), { ...summaryHeader(full), id: "another" }]);
    gateway.getVideoSummary.mockResolvedValue(full);
    render(<VideoSummaryPanel {...historyProps} />);
    const select = await screen.findByLabelText("视频总结历史结果");
    expect(select).toHaveValue("new");
    fireEvent.change(select, { target: { value: full.id } });
    expect(gateway.getVideoSummary).not.toHaveBeenCalled();
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(summary.result.overview)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "确认查看总结" }));
    expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
    fireEvent.change(select, { target: { value: "another" } });
    expect(gateway.getVideoSummary).toHaveBeenCalledExactlyOnceWith(full.id);
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(gateway.prepareSummaryTask).not.toHaveBeenCalled();
    expect(gateway.startSummaryTask).not.toHaveBeenCalled();
  });

  it("protects an unread completed summary if playback was rewound before completion", async () => {
    const { task, summary } = createSummaryFixtures();
    gateway.startSummaryTask.mockResolvedValue({ ...task, status: "completed", outputSummaryId: summary.id });
    gateway.getVideoSummary.mockResolvedValue(summary);
    const { rerender } = render(<VideoSummaryPanel {...historyProps} playbackCutoffMs={1_600_000} />);
    fireEvent.click(await screen.findByRole("button", { name: "准备并查看发送清单" }));
    rerender(<VideoSummaryPanel {...historyProps} />);
    fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
    expect(await screen.findByRole("button", { name: "确认查看总结" })).toBeInTheDocument();
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(screen.queryByText(summary.result.overview)).not.toBeInTheDocument();
  });

  it("shows an explicitly confirmed full-video result without asking again", async () => {
    const { task, summary } = createSummaryFixtures();
    const full = { scope: "full_video", playbackCutoffMs: null };
    gateway.prepareSummaryTask.mockResolvedValue({ ...task, ...full, status: "prepared", spoilerConfirmed: true });
    gateway.previewSummaryDispatch.mockResolvedValue({ taskId: task.id, ...full, frames: [], receiver: "Codex" });
    gateway.startSummaryTask.mockResolvedValue({ ...task, ...full, status: "completed", outputSummaryId: summary.id });
    gateway.getVideoSummary.mockResolvedValue({ ...summary, ...full });
    render(<VideoSummaryPanel {...historyProps} />);
    fireEvent.click(await screen.findByRole("radio", { name: /完整视频/ }));
    fireEvent.click(screen.getByRole("checkbox", { name: /确认分析完整视频/ }));
    fireEvent.click(screen.getByRole("button", { name: "准备并查看发送清单" }));
    fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
    expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
    expect(gateway.prepareSummaryTask).toHaveBeenCalledWith(expect.objectContaining({ ...full, spoilerConfirmed: true }));
  });

  it("loads one detail out of twenty and keeps the history usable after a bad result", async () => {
    const { summary } = createSummaryFixtures(10_000);
    const headers = Array.from({ length: 20 }, (_, index) => ({ ...summaryHeader(summary), id: String(index) }));
    gateway.listVideoSummaries.mockResolvedValue(headers);
    gateway.getVideoSummary.mockResolvedValueOnce({ ...summary, id: "0", subtitleVersionId: "wrong" })
      .mockResolvedValueOnce({ ...summary, id: "19" });
    render(<VideoSummaryPanel {...historyProps} />);
    const select = await screen.findByLabelText("视频总结历史结果");
    expect(await screen.findByRole("alert")).toHaveTextContent("总结结果与当前任务或发送范围不匹配");
    expect(gateway.getVideoSummary).toHaveBeenCalledExactlyOnceWith("0");
    expect(screen.queryByText(summary.result.overview)).not.toBeInTheDocument();
    fireEvent.change(select, { target: { value: "19" } });
    expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
    expect(gateway.getVideoSummary).toHaveBeenCalledTimes(2);
    expect(gateway.getVideoSummary).toHaveBeenLastCalledWith("19");
  });

  it("checks the playback point when pending history actually arrives", async () => {
    const { summary } = createSummaryFixtures();
    let resolveHistory!: (items: ReturnType<typeof summaryHeader>[]) => void;
    gateway.listVideoSummaries.mockReturnValueOnce(new Promise(resolve => { resolveHistory = resolve; }));
    const { rerender } = render(<VideoSummaryPanel {...historyProps} playbackCutoffMs={1_600_000} />);
    rerender(<VideoSummaryPanel {...historyProps} />);
    await act(async () => resolveHistory([summaryHeader(summary)]));
    expect(screen.getByLabelText("视频总结历史结果")).toHaveValue("new");
    expect(screen.queryByText(summary.result.title)).not.toBeInTheDocument();
    expect(gateway.listVideoSummaries).toHaveBeenCalledTimes(1);
  });

  it("retains prepared materials when starting fails and can retry without preparing again", async () => {
    gateway.startSummaryTask.mockRejectedValueOnce(new Error("暂时不能启动"));
    const { task } = createSummaryFixtures();
    gateway.resumeSummaryTask.mockResolvedValue(task);
    render(<VideoSummaryPanel projectId="project-1" playbackCutoffMs={1_000} durationMs={5_000}
      sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "准备并查看发送清单" }));
    fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
    expect(await screen.findByText("暂时不能启动")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "开始总结" }));
    fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
    await waitFor(() => expect(gateway.resumeSummaryTask).toHaveBeenCalledWith(task.id, "confirmed-hash"));
    expect(gateway.prepareSummaryTask).toHaveBeenCalledTimes(1);
  });

it("retries a failed completed-result read without sending another task", async () => {
  const { task, summary } = createSummaryFixtures();
  gateway.listSummaryTasks.mockResolvedValue([]);
  gateway.listVideoSummaries.mockResolvedValue([]);
  gateway.startSummaryTask.mockResolvedValue({ ...task, status: "completed", outputSummaryId: summary.id });
  gateway.getVideoSummary.mockRejectedValueOnce(new Error("读取暂时失败")).mockResolvedValue(summary);
  render(<VideoSummaryPanel projectId="project-1" playbackCutoffMs={1_600_000} durationMs={5_200_000}
    sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "准备并查看发送清单" }));
  fireEvent.click(await screen.findByRole("button", { name: "确认发送并开始" }));
  expect(await screen.findByText("读取暂时失败")).toBeInTheDocument();
  const sends = gateway.startSummaryTask.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "重新读取总结" }));
  expect(await screen.findByRole("heading", { name: summary.result.title })).toBeInTheDocument();
  expect(gateway.getVideoSummary).toHaveBeenCalledTimes(2);
  expect(gateway.startSummaryTask).toHaveBeenCalledTimes(sends);
});

});

it.each(["cancelled", "running"] as const)("preserves %s cancellation acknowledgement against a batched old poll", async (status) => {
  const { task } = createSummaryFixtures();
  let finishPoll!: (value: typeof task) => void;
  let finishCancel!: (value: typeof task) => void;
  gateway.listSummaryTasks.mockResolvedValue([task]);
  gateway.listVideoSummaries.mockResolvedValue([]);
  gateway.getSummaryTask.mockImplementation(() => new Promise(resolve => { finishPoll = resolve; }));
  gateway.cancelSummaryTask.mockImplementation(() => new Promise(resolve => { finishCancel = resolve; }));
  render(<VideoSummaryPanel projectId={task.projectId} playbackCutoffMs={1_000} durationMs={5_000}
    sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
  await waitFor(() => expect(finishPoll).toBeTypeOf("function"), { timeout: 2500 });
  fireEvent.click(screen.getByRole("button", { name: "取消总结" }));
  await act(async () => {
    finishCancel({ ...task, status, stage: status === "cancelled" ? "cancelled" : "cancelling", cancelRequested: true });
    await Promise.resolve();
    finishPoll(task);
    await Promise.resolve();
  });
  if (status === "cancelled") expect(screen.queryByRole("heading", { name: "正在分析视频内容" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "取消总结" })).not.toBeInTheDocument();
  if (status === "cancelled") expect(screen.getByText(/已取消/)).toBeInTheDocument();
  else {
    expect(screen.getByRole("button", { name: "正在停止总结" })).toBeDisabled();
    const previousPoll = finishPoll;
    await waitFor(() => expect(finishPoll).not.toBe(previousPoll), { timeout: 2500 });
    await act(async () => finishPoll({ ...task, status: "cancelled", stage: "cancelled", cancelRequested: true }));
    expect(screen.getByText(/已取消/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "正在停止总结" })).not.toBeInTheDocument();
  }
});


it("shows uncertain export status without success or automatic repeat export", async () => {
  const { task, summary } = createSummaryFixtures();
  gateway.listSummaryTasks.mockResolvedValue([{ ...task, status: "completed", outputSummaryId: summary.id }]);
  gateway.listVideoSummaries.mockResolvedValue([summaryHeader(summary)]);
  gateway.getVideoSummary.mockResolvedValue(summary);
  gateway.chooseSummaryExportDirectory.mockResolvedValue("W:/reports");
  gateway.exportVideoSummary.mockReset().mockRejectedValue(new Error("报告导出已返回，但保存结果尚未确认。请先检查所选目录，避免重复导出。"));
  render(<VideoSummaryPanel projectId="project-1" playbackCutoffMs={1_600_000} durationMs={5_200_000}
    sourceVersion={{ id: "subtitle-1" } as SubtitleVersion} translationVersion={null} onPrepareSubtitles={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "保存 Markdown 报告" }));
  expect(await screen.findByText(/保存结果尚未确认/)).toBeInTheDocument();
  expect(screen.queryByText(/报告已保存/)).not.toBeInTheDocument();
  expect(gateway.exportVideoSummary).toHaveBeenCalledTimes(1);
});
