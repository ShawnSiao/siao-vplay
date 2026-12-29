import { useEffect, useState } from "react";
import type { AiServiceUsage } from "../../generated/ai-service-usage";
import { getAiServiceUsage } from "./gateway";

type Entry = AiServiceUsage["entries"][number];
const labels: Record<string, string> = {
  summary: "视频总结", translation: "字幕翻译", explanation: "内容理解", learning: "学习辅助",
};

function tokenCount(value: Entry["input"], attempts: number) {
  if (value.reports === 0) return "未知";
  const amount = value.tokens.toLocaleString("zh-CN");
  return value.reports === attempts ? amount : `${amount}（${value.reports}/${attempts} 次）`;
}

function UsageRows({ serviceId }: { serviceId: string }) {
  const [result, setResult] = useState<AiServiceUsage | "failed" | null>(null);
  useEffect(() => {
    let active = true;
    void getAiServiceUsage(serviceId).then(
      (value) => { if (active) setResult(value); },
      () => { if (active) setResult("failed"); },
    );
    return () => { active = false; };
  }, [serviceId]);

  if (!result) return <span role="status">正在读取用量…</span>;
  if (result === "failed") return <span role="alert">暂时无法读取用量</span>;
  if (!result.entries.length) return <span>本机暂无任务调用记录</span>;
  return <>
    {result.entries.map((row) => (
      <section key={JSON.stringify([row.activity, row.modelId])}>
        <strong>{labels[row.activity] ?? row.activity} · {row.modelId}</strong>
        <div>
          <span>调用 {row.attempts} 次</span>
          <span>请求失败 {row.failures} 次</span>
          {row.retries > 0 && <span>自动重试 {row.retries} 次</span>}
          <span>平均耗时 {Math.round(row.elapsedMs / row.attempts).toLocaleString("zh-CN")} 毫秒</span>
        </div>
        <div>
          <span>输入 {tokenCount(row.input, row.attempts)}</span>
          <span>输出 {tokenCount(row.output, row.attempts)}</span>
          <span>缓存命中 {tokenCount(row.cached, row.attempts)}</span>
        </div>
      </section>
    ))}
    <p>Token 按服务商返回值累计，括号内显示有数据的调用次数。缓存命中属于输入。</p>
  </>;
}

export function AiServiceUsagePanel({ serviceId }: { serviceId: string }) {
  const [open, setOpen] = useState(false);
  const [refresh, setRefresh] = useState(0);
  return (
    <div className="environment-advanced environment-usage">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span>API 任务用量</span>
        <span>本机累计 <b aria-hidden="true">{open ? "⌃" : "⌄"}</b></span>
      </button>
      {open && <div className="environment-usage-detail">
        <UsageRows key={refresh} serviceId={serviceId} />
        <button type="button" className="button text" onClick={() => setRefresh(refresh + 1)}>刷新用量</button>
      </div>}
    </div>
  );
}
