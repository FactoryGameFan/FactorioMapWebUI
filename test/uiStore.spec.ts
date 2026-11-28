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
  it("defaults to Fast with clean storage", () => {
    expect(useUiStore().accuracy).toBe("fast");
  });

  it("starts at High when storage says so", () => {
    localStorage.setItem(ACCURACY_STORAGE_KEY, "high");
    setActivePinia(createPinia());
    expect(useUiStore().accuracy).toBe("high");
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

  it("reads anything but a stored high as Fast", () => {
    expect(resolveAccuracy(null)).toBe("fast");
    expect(resolveAccuracy("fast")).toBe("fast");
    expect(resolveAccuracy("High")).toBe("fast");
    expect(resolveAccuracy("1")).toBe("fast");
    expect(resolveAccuracy("high")).toBe("high");
  });

  it("is independent of the dev-mode flag", () => {
    const ui = useUiStore();
    ui.setDevMode(true);
    expect(ui.accuracy).toBe("fast");
    ui.setAccuracy("high");
    expect(ui.devMode).toBe(true);
    expect(localStorage.getItem(DEV_MODE_STORAGE_KEY)).toBe("1");
  });
});
