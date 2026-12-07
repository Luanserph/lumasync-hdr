import React from "react";
import {
  CheckCircle2,
  Circle,
  Loader2,
  Sparkles,
  XCircle,
} from "lucide-react";
import type {
  CalibrationResult,
  CalibrationStepEvent,
  SolverReport,
} from "../types";

export interface StepItem {
  id: CalibrationStepEvent["step"];
  title: string;
  status: CalibrationStepEvent["status"];
  detail: string;
}

interface Props {
  solver: SolverReport;
  steps: StepItem[];
  isRunning: boolean;
  lastResult: CalibrationResult | null;
  onRunAuto: () => void;
}

export const AutoCalibrationPanel: React.FC<Props> = ({
  solver,
  steps,
  isRunning,
  lastResult,
  onRunAuto,
}) => {
  return (
    <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
      <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
        <div>
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            Pipeline de Calibração Automática MHC2
          </h3>
          <p className="mt-1 text-xs text-zinc-400">
            Detecta hardware real (DXGI + EDID), calcula curva ST.2086/matriz 3×3, gera
            o arquivo <code className="font-mono-tech text-cyan-300">.icm</code> ICC v4 e ativa no Windows 11 via WCS.
          </p>
        </div>

        <button
          type="button"
          disabled={isRunning}
          onClick={onRunAuto}
          className="inline-flex shrink-0 items-center justify-center gap-2.5 rounded-lg bg-gradient-to-r from-cyan-500 to-sky-500 px-5 py-2.5 text-sm font-semibold text-zinc-950 shadow-lg shadow-cyan-500/20 transition-all hover:from-cyan-400 hover:to-sky-400 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-60"
        >
          {isRunning ? (
            <>
              <Loader2 className="h-4 w-4 animate-spin" />
              Calibrando Hardware...
            </>
          ) : (
            <>
              <Sparkles className="h-4 w-4" />
              Calibrar Automaticamente
            </>
          )}
        </button>
      </div>

      {/* Stepper Visual das 4 Etapas */}
      <div className="mt-4 grid grid-cols-1 gap-2.5 md:grid-cols-4">
        {steps.map((step, index) => {
          const borderCls =
            step.status === "done"
              ? "border-emerald-500/35 bg-emerald-500/[0.06]"
              : step.status === "running"
                ? "border-cyan-400/50 bg-cyan-500/[0.08]"
                : step.status === "error"
                  ? "border-rose-500/50 bg-rose-500/[0.08]"
                  : "border-zinc-800/80 bg-[#090c12]";

          return (
            <div
              key={step.id}
              className={`rounded-lg border p-3 transition-colors ${borderCls}`}
            >
              <div className="flex items-center gap-2">
                {step.status === "done" && (
                  <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                )}
                {step.status === "running" && (
                  <Loader2 className="h-4 w-4 shrink-0 animate-spin text-cyan-300" />
                )}
                {step.status === "error" && (
                  <XCircle className="h-4 w-4 shrink-0 text-rose-400" />
                )}
                {step.status === "pending" && (
                  <Circle className="h-4 w-4 shrink-0 text-zinc-600" />
                )}
                <span className="text-xs font-semibold text-zinc-200">
                  {index + 1}. {step.title}
                </span>
              </div>
              <p className="mt-1.5 text-[11px] leading-relaxed text-zinc-400">
                {step.detail}
              </p>
            </div>
          );
        })}
      </div>

      {/* Notas do Solver & Resultado Instalado */}
      <div className="mt-4 flex flex-col gap-2">
        {solver.notes.map((note, idx) => (
          <div
            key={idx}
            className="rounded-lg border border-zinc-800/70 bg-[#090c12]/90 px-3 py-2 text-xs text-zinc-300"
          >
            <span className="font-mono-tech mr-2 text-[10px] uppercase text-cyan-400">
              SOLVER
            </span>
            {note}
          </div>
        ))}

        {lastResult && (
          <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-200">
            <div className="font-semibold">
              Perfil ativo instalado: {lastResult.profile_name} (
              {(lastResult.icm_size_bytes / 1024).toFixed(1)} KB)
            </div>
            <div className="font-mono-tech mt-0.5 truncate text-[11px] text-emerald-300/80">
              {lastResult.installed_path}
            </div>
          </div>
        )}
      </div>
    </section>
  );
};
