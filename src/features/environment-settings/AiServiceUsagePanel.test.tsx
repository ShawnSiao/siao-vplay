import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { AiServiceUsagePanel } from "./AiServiceUsagePanel";
import { getAiServiceUsage } from "./gateway";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => mocks);
beforeEach(() => { mocks.invoke.mockReset(); });
const entry = {
  modelId: "model-a", activity: "summary", attempts: 3, failures: 1, retries: 1, elapsedMs: 1500,
  input: { tokens: 2345, reports: 2 }, output: { tokens: 0, reports: 0 }, cached: { tokens: 0, reports: 3 },
};

it("fetches only on demand and distinguishes partial token counts from unknown and zero", async () => {
  mocks.invoke.mockResolvedValueOnce({ entries: [entry] }).mockResolvedValueOnce({ entries: [] });
  render(<AiServiceUsagePanel serviceId="service-a" />);
  const toggle = screen.getByRole("button", { name: /API 任务用量/ });
  expect(mocks.invoke).not.toHaveBeenCalled();
  fireEvent.click(toggle);
  expect(await screen.findByText("视频总结 · model-a")).toBeInTheDocument();
  expect(mocks.invoke).toHaveBeenCalledWith("get_ai_service_usage", { serviceId: "service-a" });
  for (const value of ["输入 2,345（2/3 次）", "输出 未知", "缓存命中 0", "自动重试 1 次", "请求失败 1 次", "平均耗时 500 毫秒"]) {
    expect(screen.getByText(value)).toBeInTheDocument();
  }
  fireEvent.click(screen.getByRole("button", { name: "刷新用量" }));
  expect(await screen.findByText("本机暂无任务调用记录")).toBeInTheDocument();
  expect(screen.queryByText("视频总结 · model-a")).not.toBeInTheDocument();
  fireEvent.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "false");
});

it("keeps failed reads local and lets the user retry", async () => {
  mocks.invoke.mockRejectedValueOnce(new Error("sensitive details")).mockResolvedValueOnce({ entries: [entry] });
  render(<AiServiceUsagePanel serviceId="service-b" />);
  fireEvent.click(screen.getByRole("button", { name: /API 任务用量/ }));
  expect(await screen.findByRole("alert")).toHaveTextContent("暂时无法读取用量");
  expect(screen.queryByText(/sensitive/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "刷新用量" }));
  expect(await screen.findByText("视频总结 · model-a")).toBeInTheDocument();
});

it.each([
  { attempts: 0 }, { failures: -1 }, { elapsedMs: -1 }, { retries: 4 },
  { input: null }, { output: { tokens: 10, reports: 0 } }, { cached: { tokens: 1, reports: 4 } },
])("rejects inconsistent usage totals %j", async (patch) => {
  mocks.invoke.mockResolvedValue({ entries: [{ ...entry, ...patch }] });
  await expect(getAiServiceUsage("service-c")).rejects.toThrow("AI 用量记录无效");
});
