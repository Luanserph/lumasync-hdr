import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  CheckCircle2,
  Gamepad2,
  Globe,
  Monitor,
  RefreshCw,
  Settings,
  Sliders,
  Sparkles,
} from "lucide-react";
import { api } from "./api";
import { setAppLocale, type SupportedLocale } from "./i18n";
import {
  AutoCalibrationPanel,
  type StepItem,
} from "./components/AutoCalibrationPanel";
import { FineTuningPanel } from "./components/FineTuningPanel";
import { GamingHub } from "./components/GamingHub";
import { MonitorDiagnosticCard } from "./components/MonitorDiagnosticCard";
import { PqCurveChart } from "./components/PqCurveChart";
import { PresetsHub } from "./components/PresetsHub";
import { ProfilesBackupPanel } from "./components/ProfilesBackupPanel";
import { SystemSettingsPanel } from "./components/SystemSettingsPanel";
import { VisualTestModal } from "./components/VisualTestModal";
import type {
  CalibrationParameters,
  CalibrationResult,
  DriverGuardEvent,
  GameProfile,
  GameWatcherEvent,
  MonitorDiagnostic,
  PanelPreset,
  SavedPreset,
  SystemSettingsView,
} from "./types";

type AppTab = "calibration" | "gaming" | "presets" | "system";

const INITIAL_STEPS: StepItem[] = [
  { id: "detect", title: "detect", status: "pending", detail: "DXGI 1.6 + EDID CTA-861" },
  { id: "solve", title: "solve", status: "pending", detail: "ST.2086 + DCI-P3" },
  { id: "build", title: "build", status: "pending", detail: "ICC v4 + chad + MHC2" },
  { id: "install", title: "install", status: "pending", detail: "WCS CURRENT_USER" },
];

export default function App() {
  const { t, i18n } = useTranslation();
  const [activeTab, setActiveTab] = useState<AppTab>("calibration");

  const [monitors, setMonitors] = useState<MonitorDiagnostic[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [presets, setPresets] = useState<PanelPreset[]>([]);
  const [games, setGames] = useState<GameProfile[]>([]);
  const [customPresets, setCustomPresets] = useState<SavedPreset[]>([]);
  const [systemSettings, setSystemSettings] = useState<SystemSettingsView>({
    minimize_to_tray: true,
    driver_guard_enabled: true,
    autostart_enabled: false,
  });
  const [guardLog, setGuardLog] = useState<
    Array<DriverGuardEvent & { timestamp: string }>
  >([]);
  const [activeGame, setActiveGame] = useState<GameWatcherEvent | null>(null);

  const [loading, setLoading] = useState<boolean>(true);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [toast, setToast] = useState<{
    type: "success" | "error";
    text: string;
  } | null>(null);

  const [steps, setSteps] = useState<StepItem[]>(INITIAL_STEPS);
  const [isCalibrating, setIsCalibrating] = useState(false);
  const [togglingHdr, setTogglingHdr] = useState(false);
  const [isRestoring, setIsRestoring] = useState(false);
  const [isExporting, setIsExporting] = useState(false);
  const [lastResult, setLastResult] = useState<CalibrationResult | null>(null);
  const [visualTestOpen, setVisualTestOpen] = useState(false);

  const [fineParams, setFineParams] = useState<CalibrationParameters | null>(
    null
  );

  const showToast = useCallback((type: "success" | "error", text: string) => {
    setToast({ type, text });
    window.setTimeout(() => {
      setToast((prev) => (prev?.text === text ? null : prev));
    }, 5500);
  }, []);

  const refreshDisplays = useCallback(async (preserveSelection = true) => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const [detected, dbPresets, savedGames, savedCustom, sysSettings] =
        await Promise.all([
          api.detectDisplays(),
          api.listPanelPresets(),
          api.listGames(),
          api.listCustomPresets(),
          api.getSystemSettings(),
        ]);
      setMonitors(detected);
      setPresets(dbPresets);
      setGames(savedGames);
      setCustomPresets(savedCustom);
      setSystemSettings(sysSettings);

      if (detected.length > 0) {
        setSelectedId((prev) => {
          if (
            preserveSelection &&
            prev &&
            detected.some((d) => d.dxgi.id === prev)
          ) {
            return prev;
          }
          return detected[0].dxgi.id;
        });
      }
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refreshDisplays(false);
  }, [refreshDisplays]);

  // Escuta eventos em tempo real do backend Rust
  useEffect(() => {
    const cleanups: Array<() => void> = [];

    api
      .onCalibrationStep((ev) => {
        setSteps((prev) =>
          prev.map((s) =>
            s.id === ev.step
              ? { ...s, status: ev.status, detail: ev.detail }
              : s
          )
        );
      })
      .then((fn) => cleanups.push(fn))
      .catch(() => {});

    api
      .onDisplayHdrChanged(() => {
        void refreshDisplays(true);
      })
      .then((fn) => cleanups.push(fn))
      .catch(() => {});

    api
      .onDriverGuardRestored((ev) => {
        const timestamp = new Date().toLocaleTimeString();
        setGuardLog((prev) => [{ ...ev, timestamp }, ...prev.slice(0, 19)]);
        showToast(
          "success",
          t("toasts.driverGuardRestored", { name: ev.profile_name })
        );
        void refreshDisplays(true);
      })
      .then((fn) => cleanups.push(fn))
      .catch(() => {});

    api
      .onGamingEvent((ev) => {
        setActiveGame(ev.kind === "launched" ? ev : null);
        void refreshDisplays(true);
      })
      .then((fn) => cleanups.push(fn))
      .catch(() => {});

    api
      .onTrayAction((action) => {
        if (action.startsWith("reapplied:")) {
          showToast(
            "success",
            t("toasts.reapplied", { name: action.slice("reapplied:".length) })
          );
        }
        void refreshDisplays(true);
      })
      .then((fn) => cleanups.push(fn))
      .catch(() => {});

    return () => {
      cleanups.forEach((fn) => fn());
    };
  }, [refreshDisplays, showToast, t]);

  const activeMonitor = useMemo(
    () => monitors.find((m) => m.dxgi.id === selectedId) ?? monitors[0] ?? null,
    [monitors, selectedId]
  );

  useEffect(() => {
    if (activeMonitor) {
      setFineParams(activeMonitor.solver.recommended);
      setSteps(INITIAL_STEPS);
      setLastResult(null);
    }
  }, [activeMonitor?.dxgi.id]);

  const handleRunCalibration = async (
    custom?: CalibrationParameters
  ): Promise<boolean> => {
    if (!activeMonitor) return false;
    setIsCalibrating(true);
    setSteps(INITIAL_STEPS);
    try {
      const res = await api.runAutoCalibration(activeMonitor.dxgi.id, custom);
      setLastResult(res);
      setFineParams(res.parameters);
      setMonitors((prev) =>
        prev.map((m) =>
          m.dxgi.id === res.display_id
            ? { ...m, ddc: res.ddc, wcs: res.wcs, backup: res.backup }
            : m
        )
      );
      showToast("success", t("toasts.calibrated", { name: res.profile_name }));
      await refreshDisplays(true);
      return true;
    } catch (err) {
      const msg = String(err);
      setSteps((prev) =>
        prev.map((s) =>
          s.status === "running" ? { ...s, status: "error", detail: msg } : s
        )
      );
      showToast("error", msg);
      return false;
    } finally {
      setIsCalibrating(false);
    }
  };

  const handleToggleHdr = async (enable: boolean) => {
    if (!activeMonitor) return;
    setTogglingHdr(true);
    try {
      const updated = await api.toggleHdr(activeMonitor.dxgi.id, enable);
      setMonitors((prev) =>
        prev.map((m) => (m.dxgi.id === updated.dxgi.id ? updated : m))
      );
      showToast("success", enable ? t("toasts.hdrOn") : t("toasts.hdrOff"));
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setTogglingHdr(false);
    }
  };

  const handleDdcBrightness = async (val: number) => {
    if (!activeMonitor) return;
    try {
      const updatedDdc = await api.setDdcBrightness(activeMonitor.dxgi.id, val);
      setMonitors((prev) =>
        prev.map((m) =>
          m.dxgi.id === activeMonitor.dxgi.id ? { ...m, ddc: updatedDdc } : m
        )
      );
    } catch (err) {
      showToast("error", String(err));
    }
  };

  const handleDdcContrast = async (val: number) => {
    if (!activeMonitor) return;
    try {
      const updatedDdc = await api.setDdcContrast(activeMonitor.dxgi.id, val);
      setMonitors((prev) =>
        prev.map((m) =>
          m.dxgi.id === activeMonitor.dxgi.id ? { ...m, ddc: updatedDdc } : m
        )
      );
    } catch (err) {
      showToast("error", String(err));
    }
  };

  const handleExportIcm = async () => {
    if (!activeMonitor || !fineParams) return;
    setIsExporting(true);
    try {
      const slug = activeMonitor.edid?.edid_id || "HDRMonitor";
      const fileName = `LumaSync_${slug}_${Math.round(fineParams.max_nits)}nits.icm`;
      const savedPath = await api.exportCalibrationProfile(
        activeMonitor.dxgi.id,
        fineParams,
        fileName
      );
      if (savedPath) {
        showToast("success", t("toasts.exported", { path: savedPath }));
      }
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setIsExporting(false);
    }
  };

  const handleRestoreOriginal = async () => {
    if (!activeMonitor) return;
    setIsRestoring(true);
    try {
      const msg = await api.restoreWindowsProfile(activeMonitor.dxgi.id);
      setLastResult(null);
      showToast("success", msg);
      await refreshDisplays(true);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setIsRestoring(false);
    }
  };

  const handleReapplyNow = async () => {
    try {
      const profileName = await api.reapplyCurrentCalibration(
        activeMonitor?.dxgi.id
      );
      showToast("success", t("toasts.reapplied", { name: profileName }));
      await refreshDisplays(true);
    } catch (err) {
      showToast("error", String(err));
    }
  };

  const currentLocale = (i18n.language || "pt-BR") as SupportedLocale;
  const locales: Array<{ code: SupportedLocale; label: string }> = [
    { code: "pt-BR", label: "PT" },
    { code: "en-US", label: "EN" },
    { code: "es-ES", label: "ES" },
  ];

  const tabs: Array<{ id: AppTab; label: string; icon: typeof Sliders }> = [
    { id: "calibration", label: t("tabs.calibration"), icon: Sliders },
    { id: "gaming", label: t("tabs.gaming"), icon: Gamepad2 },
    { id: "presets", label: t("tabs.presets"), icon: Globe },
    { id: "system", label: t("tabs.system"), icon: Settings },
  ];

  return (
    <div className="tech-grid-bg min-h-screen bg-[#090b10] text-zinc-100">
      {/* Barra Superior */}
      <header className="sticky top-0 z-30 border-b border-zinc-800/90 bg-[#090b10]/95 backdrop-blur-md">
        <div className="mx-auto max-w-6xl px-5 pt-3">
          <div className="flex flex-wrap items-center justify-between gap-3 pb-3">
            <div className="flex items-center gap-3">
              <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-cyan-500/40 bg-gradient-to-br from-cyan-500/20 to-amber-500/15">
                <Sparkles className="h-4 w-4 text-cyan-300" />
              </div>
              <div>
                <div className="flex items-center gap-2">
                  <h1 className="text-sm font-bold tracking-wide text-zinc-100">
                    LUMASYNC <span className="text-cyan-400">HDR</span>
                  </h1>
                  <span className="font-mono-tech rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[10px] text-zinc-400">
                    v1.1 · MHC2 ICC v4
                  </span>
                </div>
                <p className="text-[11px] text-zinc-500">{t("app.subtitle")}</p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {monitors.length > 1 && (
                <div className="flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-[#0e1118] px-2.5 py-1">
                  <Monitor className="h-3.5 w-3.5 text-zinc-500" />
                  <select
                    value={activeMonitor?.dxgi.id ?? ""}
                    onChange={(e) => setSelectedId(e.target.value)}
                    className="bg-transparent text-xs font-medium text-zinc-200 outline-none"
                  >
                    {monitors.map((m, idx) => (
                      <option
                        key={m.dxgi.id}
                        value={m.dxgi.id}
                        className="bg-zinc-950 text-zinc-100"
                      >
                        #{idx + 1}{" "}
                        {m.edid?.monitor_name || m.dxgi.friendly_name} (
                        {m.dxgi.width}×{m.dxgi.height})
                      </option>
                    ))}
                  </select>
                </div>
              )}

              {/* Seletor de Idioma PT | EN | ES */}
              <div className="flex items-center overflow-hidden rounded-lg border border-zinc-800 bg-[#0e1118] text-[11px] font-semibold">
                {locales.map((loc) => (
                  <button
                    key={loc.code}
                    type="button"
                    onClick={() => setAppLocale(loc.code)}
                    className={`px-2 py-1.5 transition ${
                      currentLocale.startsWith(loc.code.slice(0, 2))
                        ? "bg-cyan-500/20 text-cyan-200"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {loc.label}
                  </button>
                ))}
              </div>

              <button
                type="button"
                onClick={() => void refreshDisplays(true)}
                disabled={loading}
                className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-[#0e1118] px-3 py-1.5 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${loading ? "animate-spin text-cyan-400" : ""}`}
                />
                {t("app.rescan")}
              </button>
            </div>
          </div>

          {/* Barra de 4 Abas */}
          <nav className="flex gap-1 overflow-x-auto border-t border-zinc-800/70 pt-2">
            {tabs.map((tab) => {
              const Icon = tab.icon;
              const isActive = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setActiveTab(tab.id)}
                  className={`inline-flex shrink-0 items-center gap-2 border-b-2 px-3.5 py-2 text-xs font-semibold transition ${
                    isActive
                      ? "border-cyan-400 text-cyan-200"
                      : "border-transparent text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {tab.label}
                </button>
              );
            })}
          </nav>
        </div>
      </header>

      {/* Notificação Flutuante */}
      {toast && (
        <div className="fixed bottom-5 right-5 z-40 max-w-md">
          <div
            className={`flex items-start gap-2.5 rounded-lg border px-4 py-3 text-xs shadow-2xl backdrop-blur-md ${
              toast.type === "success"
                ? "border-emerald-500/40 bg-emerald-950/90 text-emerald-100"
                : "border-rose-500/40 bg-rose-950/90 text-rose-100"
            }`}
          >
            {toast.type === "success" ? (
              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
            ) : (
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            )}
            <span className="leading-relaxed">{toast.text}</span>
          </div>
        </div>
      )}

      {/* Conteúdo Principal */}
      <main className="mx-auto max-w-6xl space-y-5 px-5 py-6">
        {errorMsg && (
          <div className="flex items-start gap-3 rounded-xl border border-rose-500/35 bg-rose-500/10 p-4 text-xs text-rose-200">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            <div>
              <div className="font-semibold">{t("app.probeErrorTitle")}</div>
              <p className="mt-1 text-rose-300/90">{errorMsg}</p>
            </div>
          </div>
        )}

        {loading && !activeMonitor ? (
          <div className="flex flex-col items-center justify-center rounded-xl border border-zinc-800/80 bg-[#0e1118]/90 py-20">
            <RefreshCw className="h-7 w-7 animate-spin text-cyan-400" />
            <p className="mt-3 text-sm text-zinc-300">{t("app.loading")}</p>
          </div>
        ) : activeMonitor && fineParams ? (
          <>
            {activeTab === "calibration" && (
              <>
                <MonitorDiagnosticCard
                  monitor={activeMonitor}
                  activeParams={fineParams}
                  togglingHdr={togglingHdr}
                  onToggleHdr={handleToggleHdr}
                  onDdcBrightness={handleDdcBrightness}
                  onDdcContrast={handleDdcContrast}
                />

                <AutoCalibrationPanel
                  solver={activeMonitor.solver}
                  steps={steps}
                  isRunning={isCalibrating}
                  lastResult={lastResult}
                  onRunAuto={() => void handleRunCalibration()}
                />

                <PqCurveChart
                  monitor={activeMonitor}
                  activeParams={fineParams}
                />

                <FineTuningPanel
                  params={fineParams}
                  recommended={activeMonitor.solver.recommended}
                  isApplying={isCalibrating}
                  onChange={setFineParams}
                  onApplyCustom={() => void handleRunCalibration(fineParams)}
                  onOpenVisualTest={() => setVisualTestOpen(true)}
                />

                <ProfilesBackupPanel
                  monitor={activeMonitor}
                  presets={presets}
                  isRestoring={isRestoring}
                  isExporting={isExporting}
                  onExportIcm={() => void handleExportIcm()}
                  onRestoreOriginal={() => void handleRestoreOriginal()}
                  onLoadPreset={(params, name) => {
                    setFineParams(params);
                    showToast("success", t("toasts.presetLoaded", { name }));
                  }}
                />
              </>
            )}

            {activeTab === "gaming" && (
              <GamingHub
                activeParams={fineParams}
                games={games}
                customPresets={customPresets}
                activeGame={activeGame}
                onGamesChange={setGames}
                onNotify={showToast}
              />
            )}

            {activeTab === "presets" && (
              <PresetsHub
                monitor={activeMonitor}
                activeParams={fineParams}
                customPresets={customPresets}
                isApplying={isCalibrating}
                onLoadParams={(params, label) => {
                  setFineParams(params);
                  showToast(
                    "success",
                    t("toasts.presetLoaded", { name: label })
                  );
                }}
                onApplyParams={(params) => handleRunCalibration(params)}
                onCustomPresetsChange={setCustomPresets}
                onNotify={showToast}
              />
            )}

            {activeTab === "system" && (
              <SystemSettingsPanel
                settings={systemSettings}
                guardLog={guardLog}
                onSettingsChange={setSystemSettings}
                onReapplyNow={handleReapplyNow}
                onNotify={showToast}
              />
            )}

            <VisualTestModal
              open={visualTestOpen}
              displayId={activeMonitor.dxgi.id}
              params={fineParams}
              isApplying={isCalibrating}
              onChange={setFineParams}
              onApply={() => handleRunCalibration(fineParams)}
              onClose={() => setVisualTestOpen(false)}
            />
          </>
        ) : (
          <div className="rounded-xl border border-zinc-800 bg-[#0e1118] p-10 text-center text-sm text-zinc-400">
            {t("app.noDisplay")}
          </div>
        )}
      </main>
    </div>
  );
}
