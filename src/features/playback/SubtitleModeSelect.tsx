import { translationLanguageLabel } from "../../config/translationLanguages";
import type { SubtitleDisplayMode } from "../../types";
import type { TranslationSelector } from "./useTranslationTracks";

type Props = {
  mode: SubtitleDisplayMode;
  visible: boolean;
  hasOriginal: boolean;
  tracks: TranslationSelector;
  onChangeMode: (mode: SubtitleDisplayMode) => void;
  onChangeVisibility: (visible: boolean) => void;
};

export function SubtitleModeSelect({ mode, visible, hasOriginal, tracks, onChangeMode, onChangeVisibility }: Props) {
  const { current, languages, selectLanguage } = tracks;
  const multiple = languages.length > 1;
  const value = multiple && mode !== "original" ? `${mode}:${current?.languageCode.toLowerCase()}` : mode;
  return (
    <select
      aria-label="字幕显示"
      className={multiple ? "caption-select multilingual" : "caption-select"}
      value={visible ? value : "off"}
      onChange={event => {
        const [next, language] = event.target.value.split(":");
        onChangeVisibility(next !== "off");
        if (next === "off") return;
        if (language) selectLanguage(language);
        if (next === "translation" || next === "bilingual" || next === "original") onChangeMode(next);
      }}
    >
      <option value="original" disabled={!hasOriginal}>原文字幕</option>
      {multiple ? (
        <>
          <optgroup label="仅译文">
            {languages.map(code => (
              <option key={code} value={`translation:${code}`}>{translationLanguageLabel(code)}</option>
            ))}
          </optgroup>
          <optgroup label="双语字幕" disabled={!hasOriginal}>
            {languages.map(code => (
              <option key={code} value={`bilingual:${code}`}>双语 · {translationLanguageLabel(code)}</option>
            ))}
          </optgroup>
        </>
      ) : (
        <>
          <option value="translation" disabled={!current}>
            {current ? translationLanguageLabel(current.languageCode) : "译文字幕"}
          </option>
          <option value="bilingual" disabled={!hasOriginal || !current}>双语字幕</option>
        </>
      )}
      <option value="off">关闭字幕</option>
    </select>
  );
}
