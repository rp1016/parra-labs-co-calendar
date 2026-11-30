import { beforeEach, describe, expect, it, vi } from "vitest";

const loadData = vi.fn();
const saveData = vi.fn(async () => undefined);
vi.mock("../lib/api", () => ({ loadData, saveData }));

const { flushPendingSave, useAppStore } = await import("./store");

describe("when the data file cannot be read", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    saveData.mockClear();
  });

  it("never saves the empty workspace over it, and saves again after a good load", async () => {
    loadData.mockRejectedValueOnce(new Error("locked"));
    await useAppStore.getState().hydrate();
    expect(useAppStore.getState().loadFailed).toBe(true);

    useAppStore.getState().updateSettings({ compact: true });
    await vi.advanceTimersByTimeAsync(1000);
    await flushPendingSave();
    expect(saveData).not.toHaveBeenCalled();

    loadData.mockResolvedValueOnce(null);
    await useAppStore.getState().hydrate();
    useAppStore.getState().updateSettings({ compact: false });
    await vi.advanceTimersByTimeAsync(1000);
    expect(saveData).toHaveBeenCalled();
  });
});
