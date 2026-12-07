import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  CalibrationParameters,
  CalibrationResult,
  CalibrationStepEvent,
  DdcState,
  DisplayHdrChangedEvent,
  DriverGuardEvent,
  GameProfile,
  GameWatcherEvent,
  MonitorDiagnostic,
  PanelPreset,
  RunningProcessInfo,
  SavedPreset,
  SystemSettingsView,
} from "./types";

export const api = {
  detectDisplays: (): Promise<MonitorDiagnostic[]> =>
    invoke<MonitorDiagnostic[]>("detect_displays"),

  listPanelPresets: (): Promise<PanelPreset[]> =>
    invoke<PanelPreset[]>("list_panel_presets"),

  runAutoCalibration: (
    displayId: string,
    customParams?: CalibrationParameters
  ): Promise<CalibrationResult> =>
    invoke<CalibrationResult>("run_auto_calibration", {
      displayId,
      customParams: customParams ?? null,
    }),

  reapplyCurrentCalibration: (displayId?: string): Promise<string> =>
    invoke<string>("reapply_current_calibration", {
      displayId: displayId ?? null,
    }),

  exportCalibrationProfile: async (
    displayId: string,
    params: CalibrationParameters,
    defaultFileName: string
  ): Promise<string | null> => {
    const destPath = await save({
      title: "Exportar Perfil ICC v4 MHC2 (.icm)",
      defaultPath: defaultFileName,
      filters: [{ name: "ICC/ICM Color Profile", extensions: ["icm", "icc"] }],
    });
    if (!destPath) return null;
    return invoke<string>("export_calibration_profile", {
      displayId,
      params,
      destPath,
    });
  },

  restoreWindowsProfile: (displayId: string): Promise<string> =>
    invoke<string>("restore_windows_profile", { displayId }),

  toggleHdr: (displayId: string, enable: boolean): Promise<MonitorDiagnostic> =>
    invoke<MonitorDiagnostic>("toggle_hdr", { displayId, enable }),

  setDdcBrightness: (displayId: string, value: number): Promise<DdcState> =>
    invoke<DdcState>("set_ddc_brightness", { displayId, value }),

  setDdcContrast: (displayId: string, value: number): Promise<DdcState> =>
    invoke<DdcState>("set_ddc_contrast", { displayId, value }),

  renderHdrTestPattern: (
    patternType: "white_clip" | "black_detail" | "gamut",
    minNits: number,
    maxNits: number,
    saturationBoost?: number,
    sdrNits?: number
  ): Promise<string> =>
    invoke<string>("render_hdr_test_pattern", {
      patternType,
      minNits,
      maxNits,
      saturationBoost: saturationBoost ?? null,
      sdrNits: sdrNits ?? null,
    }),

  openNativeHdrTestWindow: (
    displayId: string,
    patternType: "white_clip" | "black_detail" | "gamut",
    minNits: number,
    maxNits: number,
    saturationBoost?: number,
    sdrNits?: number
  ): Promise<void> =>
    invoke<void>("open_native_hdr_test_window", {
      displayId,
      patternType,
      minNits,
      maxNits,
      saturationBoost: saturationBoost ?? null,
      sdrNits: sdrNits ?? null,
    }),

  closeNativeHdrTestWindow: (): Promise<void> =>
    invoke<void>("close_native_hdr_test_window"),

  // === Gaming Hub ===
  listRunningProcesses: (): Promise<RunningProcessInfo[]> =>
    invoke<RunningProcessInfo[]>("list_running_processes"),

  pickExecutableFile: async (): Promise<string | null> => {
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Executable", extensions: ["exe"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  listGames: (): Promise<GameProfile[]> => invoke<GameProfile[]>("list_games"),

  upsertGame: (game: GameProfile): Promise<GameProfile[]> =>
    invoke<GameProfile[]>("upsert_game", { game }),

  removeGame: (gameId: string): Promise<GameProfile[]> =>
    invoke<GameProfile[]>("remove_game", { gameId }),

  // === Presets & Community ===
  listCustomPresets: (): Promise<SavedPreset[]> =>
    invoke<SavedPreset[]>("list_custom_presets"),

  saveCustomPreset: (preset: SavedPreset): Promise<SavedPreset[]> =>
    invoke<SavedPreset[]>("save_custom_preset", { preset }),

  deleteCustomPreset: (presetId: string): Promise<SavedPreset[]> =>
    invoke<SavedPreset[]>("delete_custom_preset", { presetId }),

  exportPresetJson: async (
    preset: SavedPreset,
    defaultFileName: string
  ): Promise<string | null> => {
    const destPath = await save({
      defaultPath: defaultFileName,
      filters: [{ name: "LumaSync Preset", extensions: ["lumasync.json", "json"] }],
    });
    if (!destPath) return null;
    return invoke<string>("export_preset_json", { destPath, preset });
  },

  importPresetJson: async (): Promise<SavedPreset | null> => {
    const srcPath = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "LumaSync Preset", extensions: ["json"] }],
    });
    if (typeof srcPath !== "string") return null;
    return invoke<SavedPreset>("import_preset_json", { srcPath });
  },

  getCommunityPresetsFallback: (): Promise<string> =>
    invoke<string>("get_community_presets_fallback"),

  saveCommunityPresetsCache: (jsonContent: string): Promise<void> =>
    invoke<void>("save_community_presets_cache", { jsonContent }),

  openExternalUrl: (url: string): Promise<void> =>
    invoke<void>("open_external_url", { url }),

  // === System Settings ===
  getSystemSettings: (): Promise<SystemSettingsView> =>
    invoke<SystemSettingsView>("get_system_settings"),

  updateSystemSettings: (
    settings: SystemSettingsView
  ): Promise<SystemSettingsView> =>
    invoke<SystemSettingsView>("update_system_settings", {
      minimizeToTray: settings.minimize_to_tray,
      driverGuardEnabled: settings.driver_guard_enabled,
      autostartEnabled: settings.autostart_enabled,
    }),

  // === Live Events ===
  onCalibrationStep: (
    handler: (event: CalibrationStepEvent) => void
  ): Promise<UnlistenFn> =>
    listen<CalibrationStepEvent>("calibration-step", (ev) =>
      handler(ev.payload)
    ),

  onDisplayHdrChanged: (
    handler: (event: DisplayHdrChangedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<DisplayHdrChangedEvent>("display-hdr-changed", (ev) =>
      handler(ev.payload)
    ),

  onDriverGuardRestored: (
    handler: (event: DriverGuardEvent) => void
  ): Promise<UnlistenFn> =>
    listen<DriverGuardEvent>("driver-guard-restored", (ev) =>
      handler(ev.payload)
    ),

  onGamingEvent: (
    handler: (event: GameWatcherEvent) => void
  ): Promise<UnlistenFn> =>
    listen<GameWatcherEvent>("gaming-event", (ev) => handler(ev.payload)),

  onTrayAction: (handler: (action: string) => void): Promise<UnlistenFn> =>
    listen<string>("tray-action", (ev) => handler(ev.payload)),
};
