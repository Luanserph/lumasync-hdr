import React from "react";
import { useTranslation } from "react-i18next";
import { Eye, RotateCcw, SlidersHorizontal, Wand2 } from "lucide-react";
import type { CalibrationParameters } from "../types";

interface Props {
  params: CalibrationParameters;
  recommended: CalibrationParameters;
  isApplying: boolean;
  onChange: (next: CalibrationParameters) => void;
  onApplyCustom: () => void;
  onOpenVisualTest: () => void;
}

export const FineTuningPanel: React.FC<Props> = ({
  params,
  recommended,
  isApplying,
  onChange,
  onApplyCustom,
  onOpenVisualTest,
}) => {
  const { t } = useTranslation();
  const update = <K extends keyof CalibrationParameters>(
    key: K,
    value: CalibrationParameters[K]
  ) => {
    const next = { ...params, [key]: value };
    if (key === "max_nits" && next.max_full_frame_nits > next.max_nits) {
      next.max_full_frame_nits = next.max_nits;
    }
    if (key === "max_full_frame_nits" && next.max_full_frame_nits > next.max_nits) {
      next.max_full_frame_nits = next.max_nits;
    }
    onChange(next);
  };

  // Conversão aproximada da barra de brilho SDR do Windows 11 (80 nits = 0%, 480 nits = 100%)
  const windowsSdrPercent = Math.round(
    ((params.sdr_content_brightness - 80) / 400) * 100
  );

  // Pré-visualização da diagonal principal da matriz 3x3 de ganho cromático MHC2
  const satScale = 1 + (params.saturation_boost / 100) * 0.45;

  return (
    <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3.5">
        <div className="flex items-center gap-2.5">
          <SlidersHorizontal className="h-4 w-4 text-cyan-400" />
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            {t("fine.title")}
          </h3>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => onChange(recommended)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700/80 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-300 transition hover:border-zinc-600 hover:text-zinc-100"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            {t("fine.resetSolver")}
          </button>
          <button
            type="button"
            onClick={onOpenVisualTest}
            className="inline-flex items-center gap-1.5 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-3 py-1.5 text-xs font-semibold text-cyan-200 transition hover:bg-cyan-500/25"
          >
            <Eye className="h-3.5 w-3.5" />
            {t("fine.visualTest")}
          </button>
        </div>
      </div>

      {/* Sliders em Tempo Real */}
      <div className="mt-4 grid grid-cols-1 gap-5 md:grid-cols-2">
        {/* Min Nits */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium text-zinc-200">
              Min Nits (Piso de Preto ST.2086)
            </label>
            <span className="font-mono-tech text-xs font-semibold text-cyan-300">
              {params.min_nits < 0.01
                ? params.min_nits.toFixed(4)
                : params.min_nits.toFixed(3)}{" "}
              nits
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={0.6}
            step={0.0005}
            value={params.min_nits}
            onChange={(e) => update("min_nits", Number(e.target.value))}
            className="luma-slider mt-3 w-full"
          />
          <div className="mt-1.5 flex justify-between text-[10px] text-zinc-500">
            <span>0.0000 (OLED)</span>
            <span>0.045 (VA)</span>
            <span>0.30+ (IPS)</span>
          </div>
        </div>

        {/* Max Nits */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium text-zinc-200">
              Max Nits (Pico de Brilho HDR)
            </label>
            <span className="font-mono-tech text-xs font-semibold text-cyan-300">
              {Math.round(params.max_nits)} nits
            </span>
          </div>
          <input
            type="range"
            min={250}
            max={2000}
            step={10}
            value={params.max_nits}
            onChange={(e) => update("max_nits", Number(e.target.value))}
            className="luma-slider mt-3 w-full"
          />
          <div className="mt-1.5 flex justify-between text-[10px] text-zinc-500">
            <span>250</span>
            <span>600 (HDR600)</span>
            <span>1000 (OLED/HDR1000)</span>
            <span>2000</span>
          </div>
        </div>

        {/* Max Full-Frame Nits */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium text-zinc-200">
              Full-Frame Nits (Tela Cheia 100% APL)
            </label>
            <span className="font-mono-tech text-xs font-semibold text-cyan-300">
              {Math.round(params.max_full_frame_nits)} nits
            </span>
          </div>
          <input
            type="range"
            min={120}
            max={Math.max(250, Math.round(params.max_nits))}
            step={10}
            value={params.max_full_frame_nits}
            onChange={(e) =>
              update("max_full_frame_nits", Number(e.target.value))
            }
            className="luma-slider mt-3 w-full"
          />
          <div className="mt-1.5 flex justify-between text-[10px] text-zinc-500">
            <span>120 nits</span>
            <span>Limitado por Max Nits ({Math.round(params.max_nits)})</span>
          </div>
        </div>

        {/* Saturação HDR */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium text-zinc-200">
              Saturação HDR (Ganho Matriz 3×3 MHC2)
            </label>
            <span className="font-mono-tech text-xs font-semibold text-amber-300">
              +{Math.round(params.saturation_boost)}% (×{satScale.toFixed(2)})
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            value={params.saturation_boost}
            onChange={(e) => update("saturation_boost", Number(e.target.value))}
            className="luma-slider mt-3 w-full"
          />
          <div className="mt-1.5 flex justify-between text-[10px] text-zinc-500">
            <span>0% (Identidade)</span>
            <span>20% (Recomendado LCD)</span>
            <span>100% (Máximo)</span>
          </div>
        </div>

        {/* Brilho de Conteúdo SDR */}
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium text-zinc-200">
              Brilho de Conteúdo SDR (Referência)
            </label>
            <span className="font-mono-tech text-xs font-semibold text-cyan-300">
              {Math.round(params.sdr_content_brightness)} nits (Win ~
              {windowsSdrPercent}%)
            </span>
          </div>
          <input
            type="range"
            min={80}
            max={480}
            step={5}
            value={params.sdr_content_brightness}
            onChange={(e) =>
              update("sdr_content_brightness", Number(e.target.value))
            }
            className="luma-slider mt-3 w-full"
          />
          <div className="mt-1.5 flex justify-between text-[10px] text-zinc-500">
            <span>80 nits (0%)</span>
            <span>200–240 nits (Ideal Desktop)</span>
            <span>480 nits (100%)</span>
          </div>
        </div>

        {/* Toggle Gamma 2.2 LUT + Aplicar */}
        <div className="flex flex-col justify-between rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <label className="flex cursor-pointer items-start gap-3">
            <input
              type="checkbox"
              checked={params.sdr_gamma_fix}
              onChange={(e) => update("sdr_gamma_fix", e.target.checked)}
              className="mt-0.5 h-4 w-4 rounded border-zinc-600 bg-zinc-900 accent-cyan-400"
            />
            <div>
              <div className="text-xs font-medium text-zinc-200">
                1D LUT Calibrada (Correção sRGB → Gamma 2.2)
              </div>
              <p className="mt-0.5 text-[11px] text-zinc-500">
                Reduz elevação de cinzas em baixas luzes causada pela curva
                piecewise do compositor HDR do Windows 11.
              </p>
            </div>
          </label>

          <button
            type="button"
            disabled={isApplying}
            onClick={onApplyCustom}
            className="mt-3 inline-flex w-full items-center justify-center gap-2 rounded-lg border border-cyan-400/40 bg-cyan-500/20 px-4 py-2 text-xs font-semibold text-cyan-100 transition hover:bg-cyan-500/30 disabled:opacity-50"
          >
            <Wand2 className="h-3.5 w-3.5" />
            {isApplying ? t("fine.applying") : t("fine.apply")}
          </button>
        </div>
      </div>
    </section>
  );
};
