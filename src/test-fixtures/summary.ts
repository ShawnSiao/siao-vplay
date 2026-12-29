import type { SummaryTask, VideoSummary } from "../features/summary/types";

export function createSummaryFixtures(playbackCutoffMs = 1_600_000, subtitleVersionId = "subtitle-1"): { task: SummaryTask; summary: VideoSummary } {
  const [stateStart, stateEnd, retrievalStart, retrievalEnd] = playbackCutoffMs < 215_000
    ? [0.2, 0.4, 0.6, 0.8].map(fraction => Math.floor(playbackCutoffMs * fraction))
    : [194_000, 198_000, 211_000, 215_000];
  const state = { startMs: stateStart, endMs: stateEnd, subtitleCount: 2 };
  const retrieval = { startMs: retrievalStart, endMs: retrievalEnd, subtitleCount: 1 };
  const chunkCount = 7;
  const boundary = (index: number) => Math.floor(index * playbackCutoffMs / chunkCount);
  const chunks = Array.from({ length: chunkCount }, (_, ordinal) => ({
    id: `chunk-${ordinal}`,
    ordinal,
    startMs: boundary(ordinal),
    endMs: boundary(ordinal + 1) - 1,
    segmentIds: Array.from({ length: 80 }, (_, index) => `S${ordinal * 80 + index}`),
    contextSegmentIds: ordinal === 0 ? [] : [`S${ordinal * 80 - 2}`, `S${ordinal * 80 - 1}`],
    status: (ordinal < 3 ? "completed" : ordinal === 3 ? "running" : "prepared") as SummaryTask["chunks"][number]["status"],
    retryCount: 0,
  }));
  const task: SummaryTask = {
    id: "summary-task-1",
    projectId: "project-1",
    scope: "current_progress",
    playbackCutoffMs,
    analysisMode: "science_technology",
    executionKind: "codex",
    promptSnapshot: {
      schemaVersion: 1,
      taskType: "summary",
      systemRulesVersion: "siaovplay-analysis-rules-v1",
      templateId: "builtin:summary:science-technology",
      templateName: "科学技术原理",
      baseTemplateId: "builtin:summary:science-technology",
      templateRequirements: "解释机制、证据与局限",
      oneTimeRequirements: "重点说明数据流",
      composedPrompt: "受控总结提示词",
      sha256: "a".repeat(64),
    },
    subtitleVersionId,
    materialManifestSha256: "b".repeat(64),
    visualMaterialAuthorized: true,
    spoilerConfirmed: false,
    status: "running",
    stage: "analyzing_chunks",
    progress: 3 / 8,
    serviceConfigId: null,
    serviceRevision: null,
    providerId: null,
    modelId: null,
    outputSummaryId: null,
    cancelRequested: false,
    errorCode: null,
    errorMessage: null,
    createdAtMs: 1,
    updatedAtMs: 1,
    chunks,
    materialsDirectory: "W:\\SiaoVPlay\\summary-tasks\\summary-task-1",
  };
  const summary: VideoSummary = {
    id: "summary-1",
    taskId: task.id,
    projectId: task.projectId,
    protocolVersion: "siaovplay-summary-v1",
    scope: task.scope,
    playbackCutoffMs: task.playbackCutoffMs,
    analysisMode: task.analysisMode,
    subtitleVersionId: task.subtitleVersionId,
    materialManifestSha256: task.materialManifestSha256,
    visualMaterialUsed: true,
    createdAtMs: 2,
    updatedAtMs: 2,
    result: {
      formatVersion: 2,
      title: "从即时状态到外部记忆",
      overview: "视频通过层间状态、检索和外部存储解释上下文记忆的工作方式。",
      coveredChunkOrdinals: [1, 2, 3, 4, 5, 6, 7],
      speakerNarrative: [{
        title: "从上下文限制讲到外部记忆",
        body: "讲者先区分即时状态与跨会话保存，再说明检索结果如何重新进入当前上下文，论述重点从保存信息逐步转向选择和取回信息。",
        evidence: [{ kind: "video_statement", claim: "讲述顺序由状态传递进入外部检索。", subtitleIds: ["S128"], frameTimestampsMs: [], citations: [{ ...state, excerpt: "讲者从状态传递转向外部记忆。" }] }],
      }],
      timeline: [{
        title: "状态在层间传递",
        body: "讲者先说明上下文如何压缩成下一层可使用的状态。",
        evidence: [{ kind: "video_statement", claim: "讲者明确描述了层间状态转换。", subtitleIds: ["S128"], frameTimestampsMs: [stateStart], citations: [{ ...state, excerpt: "层间状态转换。" }] }],
      }],
      coreConcepts: [{
        title: "外部记忆",
        body: "可持久化信息会在需要时检索并重新加入上下文。",
        evidence: [{ kind: "subtitle_or_frame", claim: "字幕和流程图同时出现检索路径。", subtitleIds: ["S134"], frameTimestampsMs: [retrievalStart], citations: [{ ...retrieval, excerpt: "检索路径。" }] }],
      }],
      principlesOrArchitecture: [{
        title: "即时推理与跨会话保存",
        body: "模型内部状态服务即时推理，外部记忆负责跨会话保存。",
        evidence: [{ kind: "ai_inference", claim: "这一职责划分是依据当前材料作出的谨慎推导。", subtitleIds: [], frameTimestampsMs: [], citations: [] }],
      }],
      examplesAndScenarios: [{
        title: "跨会话助手",
        body: "视频用跨会话助手说明外部记忆的用途：系统在新会话中检索先前偏好，并只把当前问题相关的内容重新加入上下文。",
        evidence: [{ kind: "video_statement", claim: "讲者给出跨会话检索示例。", subtitleIds: ["S134"], frameTimestampsMs: [], citations: [{ ...retrieval, excerpt: "新会话会取回相关偏好。" }] }],
      }],
      designTradeoffs: [{
        title: "保留细节与控制噪声",
        body: "保存更多历史有利于追溯，但会增加检索噪声和上下文成本；摘要能够压缩内容，却可能遗漏之后才显得重要的细节。",
        evidence: [{ kind: "ai_inference", claim: "这一权衡由视频中的压缩与检索机制推导。", subtitleIds: [], frameTimestampsMs: [], citations: [] }],
      }],
      conclusions: [{
        title: "选择性保留信息",
        body: "压缩会丢失细节，因此系统需要决定保留什么。",
        evidence: [{ kind: "needs_external_validation", claim: "该机制的实际效果仍需外部基准验证。", subtitleIds: [], frameTimestampsMs: [], citations: [] }],
      }],
      limitations: ["没有进行外部事实检索。", "完整视频后半段尚未纳入范围。"],
      glossary: [{ term: "上下文状态", explanation: "模型当前推理可直接使用的信息表示。", subtitleIds: ["S128"], citations: [] }],
      mermaid: "flowchart LR\nInput --> State\nState --> Retrieval\nRetrieval --> Context",
    },
  };
  return { task, summary };
}
