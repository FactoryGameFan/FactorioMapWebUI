import { describe, it, expect, beforeEach } from "vite-plus/test";
import { createPinia, setActivePinia } from "pinia";
import { ACCURACY_STORAGE_KEY, resolveAccuracy } from "../src/model/accuracy";
import { DEV_MODE_STORAGE_KEY } from "../src/model/devMode";
import { useUiStore } from "../src/store/ui";

beforeEach(() => {
  localStorage.clear();
  history.replaceState(null, "", "/");
  setActivePinia(createPinia());
});

describe("useUiStore devMode", () => {
  it("defaults to off with clean storage and a bare URL", () => {
    expect(useUiStore().devMode).toBe(false);
  });

  it("starts on when storage says so", () => {
    localStorage.setItem(DEV_MODE_STORAGE_KEY, "1");
    setActivePinia(createPinia());
    expect(useUiStore().devMode).toBe(true);
  });

  it("lets ?dev=1 in the URL win over stored off", () => {
    localStorage.setItem(DEV_MODE_STORAGE_KEY, "0");
    history.replaceState(null, "", "/?dev=1");
    setActivePinia(createPinia());
    expect(useUiStore().devMode).toBe(true);
  });

  it("persists both directions through setDevMode", () => {
    const ui = useUiStore();
    ui.setDevMode(true);
    expect(ui.devMode).toBe(true);
    expect(localStorage.getItem(DEV_MODE_STORAGE_KEY)).toBe("1");

    ui.setDevMode(false);
    expect(ui.devMode).toBe(false);
    expect(localStorage.getItem(DEV_MODE_STORAGE_KEY)).toBe("0");
  });

  it("restores a stored flag in a fresh store instance", () => {
    useUiStore().setDevMode(true);
    setActivePinia(createPinia());
    expect(useUiStore().devMode).toBe(true);
  });
});

describe("useUiStore accuracy", () => {
  it("defaults to Fast, then High with clean storage, and stores nothing by itself", () => {
    const ui = useUiStore();
    expect(ui.accuracy).toBe("fast-then-high");
    ui.setDevMode(true);
    expect(localStorage.getItem(ACCURACY_STORAGE_KEY)).toBeNull();
  });

  it.each(["fast", "high", "fast-then-high"])("starts at a stored %s", (stored) => {
    localStorage.setItem(ACCURACY_STORAGE_KEY, stored);
    setActivePinia(createPinia());
    expect(useUiStore().accuracy).toBe(stored);
  });

  it("persists both directions through setAccuracy, under fmw.accuracy", () => {
    expect(ACCURACY_STORAGE_KEY).toBe("fmw.accuracy");
    const ui = useUiStore();
    ui.setAccuracy("high");
    expect(ui.accuracy).toBe("high");
    expect(localStorage.getItem(ACCURACY_STORAGE_KEY)).toBe("high");

    ui.setAccuracy("fast");
    expect(ui.accuracy).toBe("fast");
    expect(localStorage.getItem(ACCURACY_STORAGE_KEY)).toBe("fast");
  });

  it("restores a stored setting in a fresh store instance", () => {
    useUiStore().setAccuracy("high");
    setActivePinia(createPinia());
    expect(useUiStore().accuracy).toBe("high");
  });

  it("keeps a stored fast or high, and reads anything else as the default", () => {
    expect(resolveAccuracy("fast")).toBe("fast");
    expect(resolveAccuracy("high")).toBe("high");
    for (const other of [null, "", "High", "1"]) {
      expect(resolveAccuracy(other)).toBe("fast-then-high");
    }
  });

  it("is independent of the dev-mode flag", () => {
    const ui = useUiStore();
    ui.setDevMode(true);
    expect(ui.accuracy).toBe("fast-then-high");
    ui.setAccuracy("high");
    expect(ui.devMode).toBe(true);
    expect(localStorage.getItem(DEV_MODE_STORAGE_KEY)).toBe("1");
  });
});
