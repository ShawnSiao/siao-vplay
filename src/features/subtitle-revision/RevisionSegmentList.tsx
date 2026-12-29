import { memo, useLayoutEffect, useRef, useState } from "react";
import type { SubtitleSegment } from "../../types";
import { formatTranscriptTime } from "../playback/subtitleTranscriptModel";
import { issueOptions, revisionPageSize } from "./revisionViewPolicy";
import "./revision-segment-list.css";

type Props = {
  segments: SubtitleSegment[];
  searching: boolean;
  activeSegment: SubtitleSegment | null;
  selectedIds: ReadonlySet<string>;
  onToggle?: (id: string) => void;
  onSelect: (segment: SubtitleSegment) => void;
};

export const RevisionSegmentList = memo(function RevisionSegmentList({
  segments, searching, activeSegment, selectedIds, onToggle, onSelect,
}: Props) {
  const list = useRef<HTMLDivElement>(null);
  const [page, setPage] = useState(() => {
    const index = activeSegment && !searching ? segments.indexOf(activeSegment) : 0;
    return Math.max(0, Math.floor(index / revisionPageSize));
  });
  const pageCount = Math.ceil(segments.length / revisionPageSize);
  const start = page * revisionPageSize;
  const rows = segments.slice(start, start + revisionPageSize);
  const goTo = (next: number) => {
    if (next === 0 || next === pageCount - 1) list.current?.focus({ preventScroll: true });
    setPage(next);
  };
  useLayoutEffect(() => {
    const container = list.current;
    if (!container) return;
    const current = container.querySelector<HTMLElement>(".active");
    container.scrollTop = current ? current.offsetTop - (container.clientHeight - current.offsetHeight) / 2 : 0;
  }, [page]);

  return (
    <div className="revision-segment-window">
      {pageCount > 1 && (
        <div className="revision-segment-pager" role="group" aria-label="逐句字幕分页">
          <span role="status">{start + 1}–{start + rows.length} / {segments.length}</span>
          <button type="button" className="button quiet" disabled={page === 0} onClick={() => goTo(page - 1)}>上一页</button>
          <button type="button" className="button quiet" disabled={page === pageCount - 1} onClick={() => goTo(page + 1)}>下一页</button>
        </div>
      )}
      <div className="revision-segment-list" ref={list} tabIndex={-1}>
        {rows.length === 0 && <p className="revision-empty-copy" role="status">{searching ? "未找到匹配的字幕。" : "当前字幕轨没有字幕。"}</p>}
        {rows.map((segment) => {
          const active = segment === activeSegment;
          const marker = issueOptions.find(([kind]) => kind === segment.issueKind)?.[1];
          return (
            <div className={active ? "active" : ""} key={segment.id}>
              {onToggle && (
                <input
                  type="checkbox"
                  aria-label={`选择第 ${segment.ordinal} 条字幕重译`}
                  checked={selectedIds.has(segment.id)}
                  onChange={() => onToggle(segment.id)}
                />
              )}
              <button type="button" aria-current={active || undefined} onClick={() => onSelect(segment)}>
                <span>{segment.ordinal} · {formatTranscriptTime(segment.startMs)}</span>
                <strong>{segment.text}</strong>
              </button>
              {marker && <em>{marker}</em>}
            </div>
          );
        })}
      </div>
    </div>
  );
});
