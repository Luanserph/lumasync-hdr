import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Monitor,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import { api } from "./api";
import {
  AutoCalibrationPanel,
  type StepItem,
} from "./components/AutoCalibrationPanel";
import { FineTuningPanel } from "./components/FineTuningPanel";
import { MonitorDiagnosticCard } from "./components/MonitorDiagnosticCard";
import { ProfilesBackupPanel } from "./components/ProfilesBackupPanel";
import { VisualTestModal } from "./components/VisualTestModal";
import type {
  CalibrationParameters,
  CalibrationResult,
  MonitorDiagnostic,
  PanelPreset,
} from "./types";

const INITIAL_STEPS: StepItem[] = [
  {
    id: "detect",
    title: "Detecção DXGI + EDID",
    status: "pending",
    detail: "Aguardando leitura de IDXGIOutput6 e bloco CTA-861.",
  },
  {
    id: "solve",
    title: "Solver de Painel",
    status: "pending",
    detail: "Combina banco de hardware real + metadados ST.2086.",
  },
  {
    id: "build",
    title: "Geração ICC v4 MHC2",
    status: "pending",
    detail: "Constrói perfil Big-Endian com matriz 3×3 e LUT 1024-pt.",
  },
  {
    id: "install",
    title: "Instalação Windows WCS",
    status: "pending",
    detail: "Associa ao CPST_EXTENDED_DISPLAY_COLOR_MODE.",
  },
];

export default function App() {
  const [monitors, setMonitors] = useState<MonitorDiagnostic[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [presets, setPresets] = useState<PanelPreset[]>([]);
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
      const [detected, dbPresets] = await Promise.all([
        api.detectDisplays(),
        api.listPanelPresets(),
      ]);
      setMonitors(detected);
      setPresets(dbPresets);

      if (detected.length > 0) {
        setSelectedId((prev) => {
          if (preserveSelection && prev && detected.some((d) => d.dxgi.id === prev)) {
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

  // Escuta eventos em tempo real das 4 etapas do pipeline Rust
  useEffect(() => {
    let unlisten: (() => void) | undefined;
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
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      unlisten?.();
    };
  }, []);

  // Escuta mudanças externas de modo HDR/SDR (WM_DISPLAYCHANGE watcher)
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api
      .onDisplayHdrChanged((ev) => {
        if (ev.osd_action) {
          showToast("success", ev.osd_action);
        }
        void refreshDisplays(true);
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      unlisten?.();
    };
  }, [refreshDisplays, showToast]);

  const activeMonitor = useMemo(
    () => monitors.find((m) => m.dxgi.id === selectedId) ?? monitors[0] ?? null,
    [monitors, selectedId]
  );

  // Sincroniza sliders de ajuste fino quando o monitor selecionado muda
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
      showToast(
        "success",
        res.osd_brightness_note
          ? `Perfil '${res.profile_name}' ativo em CURRENT_USER. ${res.osd_brightness_note}`
          : `Perfil '${res.profile_name}' instalado e ativado imediatamente em CURRENT_USER.`
      );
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
      showToast(
        "success",
        enable
          ? "Modo HDR ativado no monitor via DisplayConfig."
          : "Modo HDR desativado (SDR restaurado)."
      );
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
        showToast("success", `Perfil .icm exportado para: ${savedPath}`);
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

  return (
    <div className="tech-grid-bg min-h-screen bg-[#090b10] text-zinc-100">
      {/* Barra Superior */}
      <header className="sticky top-0 z-30 border-b border-zinc-800/90 bg-[#090b10]/90 backdrop-blur-md">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 px-5 py-3">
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
                  WIN11 · MHC2 ICC v4
                </span>
              </div>
              <p className="text-[11px] text-zinc-500">
                Calibração automática de hardware via DXGI 1.6, EDID CTA-861 & WCS
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2.5">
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

            <button
              type="button"
              onClick={() => void refreshDisplays(true)}
              disabled={loading}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-[#0e1118] px-3 py-1.5 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${loading ? "animate-spin text-cyan-400" : ""}`}
              />
              Reescanear Hardware
            </button>
          </div>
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
              <div className="font-semibold">
                Não foi possível consultar o subsistema de vídeo do Windows
              </div>
              <p className="mt-1 text-rose-300/90">{errorMsg}</p>
            </div>
          </div>
        )}

        {loading && !activeMonitor ? (
          <div className="flex flex-col items-center justify-center rounded-xl border border-zinc-800/80 bg-[#0e1118]/90 py-20">
            <RefreshCw className="h-7 w-7 animate-spin text-cyan-400" />
            <p className="mt-3 text-sm text-zinc-300">
              Consultando DXGI 1.6, Registro EDID e Windows Color System...
            </p>
          </div>
        ) : activeMonitor && fineParams ? (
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
                showToast(
                  "success",
                  `Preset '${name}' carregado nos controles de Ajuste Fino.`
                );
              }}
            />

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
            Nenhum monitor ativo detectado via DXGI.
          </div>
        )}
      </main>
    </div>
  );
}
