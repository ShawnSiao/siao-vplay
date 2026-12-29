import { revisionTrack } from "../test/revisionTrack";
import { RemoteUrlDialog } from "../components/RemoteUrlDialog";
import { useState } from "react";
import { mockIPC } from "@tauri-apps/api/mocks";
import { PreparationScreen } from "../components/PreparationScreen";
import { SubtitleRevisionDialog } from "../components/SubtitleRevisionDialog";
import type { Project, SubtitleSegmentEdit, SubtitleVersion } from "../types";

const longRevision = new URLSearchParams(location.search).has("longRevision");
const segmentCount = longRevision ? 10_000 : 2;
const project = { id: "recovery-fixture", title: "交互验收样例", revision: 1, playbackState: { positionMs: longRevision ? 9_599_750 : 0 } } as Project;
const versions: SubtitleVersion[] = [
  revisionTrack("original", segmentCount, "en", project.id),
  revisionTrack("translation", segmentCount, "zh-cn", project.id),
];

let saveCount = 1;
mockIPC((command, args) => {
  if (command === "get_public_resolver_disclosure") return { receiver: "https://resolver.example", resolverBase: "https://resolver.example/status/" };
  if (command !== "revise_subtitle_version") throw new Error(`Unexpected fixture command: ${command}`);
  const input = (args as Record<string, unknown>).input as { baseVersionId: string; segmentEdits: SubtitleSegmentEdit[] };
  const base = versions.find((v) => v.id === input.baseVersionId)!;
  const version = { ...base, id: `${base.role}-${++saveCount}`, versionNumber: saveCount, projectRevision: saveCount, parentVersionId: base.id,
    segments: base.segments.map((segment) => {
      const edit = input.segmentEdits.find((edit) => edit.segmentId === segment.id);
      return {
        ...segment, id: `v${saveCount}-${segment.lineageId}`, text: edit?.text ?? segment.text,
        issueKind: edit?.issueKind === "none" ? null : edit?.issueKind ?? segment.issueKind,
      };
    }),
  };
  versions.push(version);
  return version;
});

export function RecoveryPreview({ preparation = false, remoteUrl = false }: { preparation?: boolean; remoteUrl?: boolean }) {
  const [closed, setClosed] = useState(false);
  const [retranslateIds, setRetranslateIds] = useState<string[]>([]);
  const [cancelling, setCancelling] = useState(false);
  if (retranslateIds.length) return <output>{retranslateIds.join(",")}</output>;
  if (closed) return <p>已返回媒体库</p>;
  if (remoteUrl) return <RemoteUrlDialog previewMode={false} onClose={() => setClosed(true)} onImported={() => setClosed(true)} />;
  return preparation ? <PreparationScreen project={project} forceProxy={false} error={null}
    progress={{ requestId: "fixture", projectId: project.id, stage: new URLSearchParams(window.location.search).has("queued") ? "queued" : "transcode", status: cancelling ? "cancelling" : "running" }}
    canCancel cancelling={cancelling} onRetry={() => undefined} onBack={() => setClosed(true)}
    onCancel={() => setCancelling(true)} /> :
    <SubtitleRevisionDialog project={project} versions={versions} onClose={() => setClosed(true)} onVersionCreated={async () => undefined} onRetranslate={setRetranslateIds} />;
}
