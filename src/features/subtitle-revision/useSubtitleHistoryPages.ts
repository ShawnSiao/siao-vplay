import { useEffect, useRef, useState } from "react";
import { commandError, getPlaybackSubtitles } from "../../lib/desktop";
import { readSubtitleMetadataPage } from "../../lib/subtitleMetadataPageGateway";
import type { SubtitleMetadataPage } from "../../generated/subtitle-metadata-page";
import type { SubtitleVersion } from "../../types";

export type HistoryPagination = { offset: number; count: number; totalCount: number; loading: boolean; error: string | null;
  previous?: () => void; next?: () => void; reload: () => void };
type Catalog = { currentVersions: SubtitleVersion[]; page: SubtitleMetadataPage };
const PAGE_SIZE = 24;

async function loadCatalog(projectId: string, revisionLanguage: string | null): Promise<Catalog> {
  const [tracks, page] = await Promise.all([
    revisionLanguage === null ? null : getPlaybackSubtitles(projectId, revisionLanguage),
    readSubtitleMetadataPage(projectId, 0),
  ]);
  if (tracks) {
    const counts = new Map(page.currentVersions.map(item => [item.id, item.segmentCount]));
    if (tracks.inventory.length !== counts.size || tracks.inventory.some(item => counts.get(item.id) !== item.segmentCount)) {
      throw new Error("字幕版本已变化，请重新读取");
    }
  }
  return { currentVersions: tracks?.versions ?? [], page };
}

export function useSubtitleHistoryPages(projectId: string, revisionLanguage: string | null) {
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pageError, setPageError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const sequence = useRef(0);
  const pending = useRef(false);
  useEffect(() => {
    const request = ++sequence.current;
    void loadCatalog(projectId, revisionLanguage).then(result => {
      if (request === sequence.current) setCatalog(result);
    }).catch((cause: unknown) => { if (request === sequence.current) setError(commandError(cause).message); });
    return () => { sequence.current += 1; pending.current = false; };
  }, [projectId, revisionLanguage, attempt]);
  const readPage = async (offset: number, reload = false) => {
    if (!catalog || pending.current) return;
    pending.current = true;
    setLoading(true); setPageError(null);
    const request = ++sequence.current;
    try {
      const page = await readSubtitleMetadataPage(projectId, offset, reload ? undefined : catalog.page.snapshotToken);
      if (!reload && page.totalCount !== catalog.page.totalCount) throw new Error("字幕历史已变化，请重新读取");
      if (request === sequence.current) setCatalog(current => current ? { ...current, page } : current);
    } catch (cause: unknown) {
      if (request === sequence.current) setPageError(commandError(cause).message);
    } finally {
      if (request === sequence.current) { pending.current = false; setLoading(false); }
    }
  };
  const page = catalog?.page;
  const pagination: HistoryPagination | undefined = page ? {
    offset: page.offset, count: page.items.length, totalCount: page.totalCount, loading, error: pageError,
    previous: page.offset > 0 ? () => { void readPage(Math.max(0, page.offset - PAGE_SIZE)); } : undefined,
    next: page.nextOffset !== null ? () => { void readPage(page.nextOffset!); } : undefined,
    reload: () => { void readPage(0, true); },
  } : undefined;
  return { catalog, pagination, error, retry: () => { setError(null); setAttempt(value => value + 1); } };
}
