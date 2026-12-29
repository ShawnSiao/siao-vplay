import { useMemo, type CSSProperties, type RefObject } from "react";
import type { SubtitleSegment } from "../../types";
import { prepareCaptionTiming } from "./captionTiming";
import { useMediaPlaybackClock } from "./useMediaPlaybackClock";

type KaraokeCaptionLineProps = {
  segment: SubtitleSegment;
  videoRef?: RefObject<HTMLVideoElement | null>;
  playing?: boolean;
  positionMs: number;
  enabled: boolean;
  highlightColor: string;
  language?: string;
};

export function KaraokeCaptionLine({
  segment,
  videoRef,
  playing = false,
  positionMs,
  enabled,
  highlightColor,
  language,
}: KaraokeCaptionLineProps) {
  const timing = useMemo(() => enabled ? prepareCaptionTiming(segment) : null, [enabled, segment]);
  const clock = useMediaPlaybackClock(videoRef, playing && timing !== null, positionMs);
  const fragments = timing?.(clock);
  return (
    <p className="caption-line original" lang={language}>
      {fragments
        ? fragments.map((fragment) => {
            if (fragment.kind === "plain") return <span key={fragment.key}>{fragment.text}</span>;
            const { word } = fragment;
            const style =
              word.state === "current"
                ? ({
                    "--caption-highlight": highlightColor,
                    "--caption-progress": `${Math.round(word.progress * 100)}%`,
                  } as CSSProperties)
                : undefined;
            return (
              <span
                key={fragment.key}
                className={`caption-word ${word.state}`}
                style={style}
              >
                {fragment.text}
              </span>
            );
          })
        : segment.text}
    </p>
  );
}
