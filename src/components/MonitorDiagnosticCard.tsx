import React, { useState } from "react";
import {
  Activity,
  AlertTriangle,
  Cpu,
  Lock,
  Monitor,
  Power,
  Sliders,
  Sparkles,
  Sun,
} from "lucide-react";
import type { CalibrationParameters, MonitorDiagnostic } from "../types";

interface Props {
  monitor: MonitorDiagnostic;
  activeParams: CalibrationParameters;
  togglingHdr: boolean;
  onToggleHdr: (enable: boolean) => void;
  onDdcBrightness: (val: number) => void;
  onDdcContrast: (val: number) => void;
}

export const MonitorDiagnosticCard: React.FC<Props> = ({
  monitor,
  activeParams,
  togglingHdr,
  onToggleHdr,
  onDdcBrightness,
  onDdcContrast,
}) => {
  const { dxgi, edid, ddc, solver } = monitor;
  const [localBrightness, setLocalBrightness] = useState<number>(
    ddc.brightness?.current ?? 50
  );
  const [localContrast, setLocalContrast] = useState<number>(
    ddc.contrast?.current ?? 50
  );
  const [showBitDepthHelp, setShowBitDepthHelp] = useState<boolean>(false);

  React.useEffect(() => {
    if (ddc.brightness) setLocalBrightness(ddc.brightness.current);
    if (ddc.contrast) setLocalContrast(ddc.contrast.current);
  }, [ddc.brightness?.current, ddc.contrast?.current, dxgi.id]);

  const displayName =
    edid?.monitor_name || dxgi.friendly_name || dxgi.device_name;
  const edidPeak = solver.edid_reported_peak_nits;
  const targetPeak = activeParams.max_nits;
  const delta = edidPeak !== null ? targetPeak - edidPeak : null;
  const showLowBitDepthWarning = dxgi.hdr_enabled && dxgi.bits_per_color < 10;

  const matchBadge =
    solver.match_source === "exact_edid"
      ? {
          label: "DB Hardware Exato",
          cls: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30",
        }
      : solver.match_source === "model_pattern"
        ? {
            label: "DB Modelo Correspondente",
            cls: "bg-cyan-500/15 text-cyan-300 border-cyan-500/30",
          }
        : {
            label: "Heurística EDID + DXGI",
            cls: "bg-amber-500/15 text-amber-300 border-amber-500/30",
          };

  return (
    <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
      {/* Cabeçalho do Monitor + Toggle HDR */}
      <div className="flex flex-wrap items-start justify-between gap-4 border-b border-zinc-800/80 pb-4">
        <div className="flex items-start gap-3.5">
          <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-lg border border-cyan-500/30 bg-cyan-500/10 text-cyan-300">
            <Monitor className="h-5 w-5" />
          </div>
          <div>
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-lg font-semibold tracking-tight text-zinc-100">
                {displayName}
              </h2>
              {edid && (
                <span className="font-mono-tech rounded border border-zinc-700/80 bg-zinc-900 px-2 py-0.5 text-[11px] font-medium text-zinc-300">
                  EDID {edid.edid_id}
                </span>
              )}
              <span
                className={`rounded border px-2 py-0.5 text-[11px] font-medium ${matchBadge.cls}`}
              >
                {matchBadge.label}
              </span>
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-zinc-400">
              <span className="inline-flex items-center gap-1.5">
                <Cpu className="h-3.5 w-3.5 text-zinc-500" />
                {dxgi.adapter_name}
              </span>
              <span className="font-mono-tech inline-flex items-center gap-1.5 text-zinc-300">
                {dxgi.width}×{dxgi.height} @ {Math.round(dxgi.refresh_rate_hz)}Hz ·{" "}
                <span
                  className={
                    showLowBitDepthWarning ? "font-semibold text-amber-300" : ""
                  }
                >
                  {dxgi.bits_per_color}-bit
                </span>
                {showLowBitDepthWarning && (
                  <button
                    type="button"
                    onClick={() => setShowBitDepthHelp((v) => !v)}
                    className="inline-flex items-center gap-1 rounded border border-amber-400/50 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300 transition hover:bg-amber-500/25"
                    title="HDR ativo com menos de 10 bits por canal — clique para ver como configurar 10 bpc"
                  >
                    <AlertTriangle className="h-3 w-3" />
                    8-bit em HDR (trocar para 10 bpc)
                  </button>
                )}
              </span>
              <span className="text-zinc-500">{dxgi.device_name}</span>
            </div>
          </div>
        </div>

        {/* Botão de Alternância HDR do Windows */}
        <div className="flex items-center gap-3">
          <div className="text-right">
            <div className="text-[11px] uppercase tracking-wider text-zinc-500">
              Windows Advanced Color
            </div>
            <div className="font-mono-tech text-xs font-medium text-zinc-300">
              {dxgi.color_space}
            </div>
          </div>
          <button
            type="button"
            disabled={!dxgi.hdr_supported || togglingHdr}
            onClick={() => onToggleHdr(!dxgi.hdr_enabled)}
            className={`inline-flex items-center gap-2 rounded-lg border px-3.5 py-2 text-xs font-semibold transition-all ${
              dxgi.hdr_enabled
                ? "border-cyan-400/50 bg-cyan-500/20 text-cyan-200 hover:bg-cyan-500/30"
                : "border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600 hover:bg-zinc-800"
            } disabled:cursor-not-allowed disabled:opacity-45`}
            title={
              dxgi.hdr_supported
                ? "Alternar estado HDR via SetDisplayConfig / DisplayConfigSetDeviceInfo"
                : "Este monitor não reportou suporte a HDR no Windows"
            }
          >
            <Power className="h-3.5 w-3.5" />
            {togglingHdr
              ? "Alternando..."
              : dxgi.hdr_enabled
                ? "HDR ATIVO"
                : "HDR DESLIGADO"}
          </button>
        </div>
      </div>

      {/* Alerta Amarelo de 8-bit em Modo HDR (instrução NVIDIA Control Panel) */}
      {showLowBitDepthWarning && (
        <div className="mt-3.5 flex items-start gap-2.5 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3.5 py-2.5 text-xs text-amber-100">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
          <div className="space-y-1">
            <div className="font-semibold text-amber-200">
              Alerta de Profundidade de Cor ({dxgi.bits_per_color}-bit ativo em HDR)
            </div>
            <p className="leading-relaxed text-amber-100/90">
              Sinal HDR10 em {dxgi.bits_per_color}-bit depende de dithering temporal e pode gerar banding em gradientes.{" "}
              <span className="font-medium text-amber-200">
                Como ativar 10 bpc no Painel de Controle NVIDIA:
              </span>{" "}
              abra <em>Painel de Controle NVIDIA → Vídeo → Mudar resolução → Usar configurações de cor da NVIDIA → Profundidade de cor de saída: 10 bpc</em> (RGB Completo).
              {showBitDepthHelp && (
                <span className="mt-1 block text-[11px] text-amber-200/80">
                  Dica: se 10 bpc não aparecer em DisplayPort/HDMI na taxa máxima de Hz, verifique se o cabo é DP 1.4+ (DSC) ou HDMI 2.1, ou reduza temporariamente a taxa de atualização para confirmar o link 10-bit.
                </span>
              )}
            </p>
          </div>
        </div>
      )}

      {/* Grade de Métricas — Fonte Única de Verdade sincronizada com os sliders */}
      <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {/* Piso de Preto */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-zinc-500">
            <span>Piso de Preto (Alvo)</span>
            <Activity className="h-3.5 w-3.5 text-zinc-600" />
          </div>
          <div className="font-mono-tech mt-1.5 text-xl font-semibold text-zinc-100">
            {activeParams.min_nits < 0.01
              ? activeParams.min_nits.toFixed(4)
              : activeParams.min_nits.toFixed(3)}{" "}
            <span className="text-xs font-normal text-zinc-400">nits</span>
          </div>
          <div className="font-mono-tech mt-1 text-[11px] text-zinc-500">
            DXGI reportado: {dxgi.min_luminance.toFixed(4)} nits
          </div>
        </div>

        {/* Pico Real / Alvo vs Reportado pelo EDID */}
        <div className="rounded-lg border border-cyan-500/25 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-cyan-400/90">
            <span>Pico Alvo vs. EDID</span>
            <Sparkles className="h-3.5 w-3.5 text-cyan-400" />
          </div>
          <div className="mt-1.5 flex items-baseline gap-2">
            <span className="font-mono-tech text-xl font-semibold text-cyan-200">
              {Math.round(targetPeak)}
            </span>
            <span className="text-xs text-zinc-400">nits</span>
            {delta !== null && Math.abs(delta) >= 5 && (
              <span
                className={`font-mono-tech rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                  delta > 0
                    ? "bg-emerald-500/15 text-emerald-300"
                    : "bg-amber-500/15 text-amber-300"
                }`}
              >
                {delta > 0 ? `+${Math.round(delta)}` : Math.round(delta)}
              </span>
            )}
          </div>
          <div className="font-mono-tech mt-1 text-[11px] text-zinc-400">
            EDID CTA-861:{" "}
            {edidPeak !== null
              ? `${Math.round(edidPeak)} nits`
              : "Não reportado"}{" "}
            · DXGI: {Math.round(dxgi.max_luminance)}
          </div>
        </div>

        {/* Full-Frame Sustentado */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-zinc-500">
            <span>Full-Frame (Alvo)</span>
            <Sun className="h-3.5 w-3.5 text-amber-400/80" />
          </div>
          <div className="font-mono-tech mt-1.5 text-xl font-semibold text-zinc-100">
            {Math.round(activeParams.max_full_frame_nits)}{" "}
            <span className="text-xs font-normal text-zinc-400">nits</span>
          </div>
          <div className="font-mono-tech mt-1 text-[11px] text-zinc-500">
            Brilho SDR Windows: {Math.round(dxgi.sdr_white_level_nits)} nits
          </div>
        </div>

        {/* Painel & Gamut */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="text-[11px] uppercase tracking-wider text-zinc-500">
            Arquitetura do Painel
          </div>
          <div className="mt-1.5 truncate text-sm font-semibold text-zinc-100">
            {solver.panel_type}
          </div>
          <div className="mt-1 text-[11px] text-zinc-400">
            Gamut:{" "}
            <span className="text-zinc-200">{solver.native_gamut}</span>{" "}
            <span className="font-mono-tech text-cyan-400">
              (+{Math.round(activeParams.saturation_boost)}% sat)
            </span>
          </div>
        </div>
      </div>

      {/* Primárias CIE 1931 + Controle DDC/CI Hardware */}
      <div className="mt-4 grid grid-cols-1 gap-3 lg:grid-cols-2">
        <div className="rounded-lg border border-zinc-800/70 bg-[#090c12]/80 px-3.5 py-2.5">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">
              Primárias RGB DXGI (CIE 1931 x, y)
            </span>
            {edid?.hdr_static_metadata?.eotf_smpte_st2084_pq && (
              <span className="font-mono-tech text-[10px] text-cyan-400">
                ST.2084 PQ · Type 1
              </span>
            )}
          </div>
          <div className="font-mono-tech mt-2 grid grid-cols-4 gap-2 text-[11px]">
            <div className="rounded bg-zinc-900/90 px-2 py-1">
              <span className="text-rose-400">R</span>{" "}
              {dxgi.primaries.red.x.toFixed(3)}, {dxgi.primaries.red.y.toFixed(3)}
            </div>
            <div className="rounded bg-zinc-900/90 px-2 py-1">
              <span className="text-emerald-400">G</span>{" "}
              {dxgi.primaries.green.x.toFixed(3)},{" "}
              {dxgi.primaries.green.y.toFixed(3)}
            </div>
            <div className="rounded bg-zinc-900/90 px-2 py-1">
              <span className="text-sky-400">B</span>{" "}
              {dxgi.primaries.blue.x.toFixed(3)},{" "}
              {dxgi.primaries.blue.y.toFixed(3)}
            </div>
            <div className="rounded bg-zinc-900/90 px-2 py-1">
              <span className="text-zinc-300">W</span>{" "}
              {dxgi.primaries.white_point.x.toFixed(3)},{" "}
              {dxgi.primaries.white_point.y.toFixed(3)}
            </div>
          </div>
        </div>

        <div className="rounded-lg border border-zinc-800/70 bg-[#090c12]/80 px-3.5 py-2.5">
          <div className="flex items-center justify-between">
            <span className="inline-flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
              <Sliders className="h-3 w-3" />
              DDC/CI Hardware (dxva2.dll)
            </span>
            {ddc.supported ? (
              <span className="text-[10px] font-medium text-emerald-400">
                VCP 0x10 / 0x12 Ativo
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 text-[10px] font-medium text-amber-400">
                <Lock className="h-3 w-3" />
                {ddc.locked_in_hdr ? "Bloqueado em HDR" : "Indisponível"}
              </span>
            )}
          </div>

          {ddc.supported ? (
            <div className="mt-2 grid grid-cols-2 gap-4">
              <div>
                <div className="mb-1 flex items-center justify-between gap-1 text-[11px]">
                  <span className="text-zinc-400">Brilho OSD (0x10)</span>
                  {ddc.osd_brightness_locked_by_hdr ? (
                    <span className="inline-flex items-center gap-1 rounded border border-amber-500/35 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-300">
                      <Lock className="h-2.5 w-2.5" />
                      Gerenciado pelo Firmware HDR
                    </span>
                  ) : (
                    <span className="font-mono-tech text-zinc-200">
                      {localBrightness}%
                    </span>
                  )}
                </div>
                <input
                  type="range"
                  min={0}
                  max={ddc.brightness?.max || 100}
                  value={ddc.osd_brightness_locked_by_hdr ? 100 : localBrightness}
                  disabled={ddc.osd_brightness_locked_by_hdr}
                  onChange={(e) => setLocalBrightness(Number(e.target.value))}
                  onMouseUp={() => {
                    if (!ddc.osd_brightness_locked_by_hdr) {
                      onDdcBrightness(localBrightness);
                    }
                  }}
                  onKeyUp={() => {
                    if (!ddc.osd_brightness_locked_by_hdr) {
                      onDdcBrightness(localBrightness);
                    }
                  }}
                  className="luma-slider w-full"
                />
              </div>
              <div>
                <div className="mb-1 flex justify-between text-[11px]">
                  <span className="text-zinc-400">Contraste OSD (0x12)</span>
                  <span className="font-mono-tech text-zinc-200">
                    {localContrast}%
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={ddc.contrast?.max || 100}
                  value={localContrast}
                  onChange={(e) => setLocalContrast(Number(e.target.value))}
                  onMouseUp={() => onDdcContrast(localContrast)}
                  onKeyUp={() => onDdcContrast(localContrast)}
                  className="luma-slider w-full"
                />
              </div>
            </div>
          ) : (
            <p className="mt-1.5 text-[11px] leading-relaxed text-zinc-400">
              {ddc.message}
            </p>
          )}
        </div>
      </div>
    </section>
  );
};
