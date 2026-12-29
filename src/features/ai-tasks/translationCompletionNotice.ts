import type { ToastNotice } from "../../components/AppToast";
import { translationTrackLabel } from "../../config/translationLanguages";

export function translationCompletionNotice(
  task: { segmentCount: number; validation: { warningCount: number } | null; targetLanguageCode?: string },
  currentProject: boolean,
): ToastNotice {
  const language = task.targetLanguageCode?.toLowerCase() ?? "zh-cn";
  const label = translationTrackLabel(language);
  if (task.validation?.warningCount) {
    return {
      title: `${label}草稿已生成`,
      message: `${currentProject ? "" : "请打开对应视频查看。"}另有 ${task.validation.warningCount} 项一致性提示，建议抽查后再使用。`,
      tone: "warning",
    };
  }
  const nextStep = language === "zh-cn" ? "当前视频可以切换为中文或双语字幕。" : "可在「字幕显示」中切换。";
  return {
    title: `${label}已准备好`,
    message: `已生成 ${task.segmentCount} 条草稿，${currentProject ? nextStep : "可返回媒体库打开对应视频查看。"}`,
    tone: "success",
  };
}
