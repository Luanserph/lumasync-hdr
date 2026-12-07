import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import type {
  CalibrationParameters,
  CalibrationResult,
  CalibrationStepEvent,
  DdcState,
  DisplayHdrChangedEvent,
  MonitorDiagnostic,
  PanelPreset,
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

  exportCalibrationProfile: async (
    displayId: string,
    params: CalibrationParameters,
    defaultFileName: string
  ): Promise<string | null> => {
    const destPath = await save({
      title: "Exportar Perfil ICC v4 MHC2 (.icm)",
      defaultPath: defaultFileName,
      filters: [{ name: "Perfil de Cor ICC/ICM", extensions: ["icm", "icc"] }],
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
};
