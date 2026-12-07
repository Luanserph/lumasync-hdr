import React, { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { TrendingUp } from "lucide-react";
import type { CalibrationParameters, MonitorDiagnostic } from "../types";

interface Props {
  monitor: MonitorDiagnostic;
  activeParams: CalibrationParameters;
}

// Função EOTF SMPTE ST.2084 (PQ 0..1 -> nits 0..10000)
function pqToNits(pq: number): number {
  const e = Math.max(0, Math.min(1, pq));
  if (e === 0) return 0;
  const m1 = 0.1593017578125;
  const m2 = 78.84375;
  const c1 = 0.8359375;
  const c2 = 18.8515625;
  const c3 = 18.6875;

  const ep = Math.pow(e, 1 / m2);
  const num = Math.max(ep - c1, 0);
  const den = c2 - c3 * ep;
  if (den <= 0) return 10000;
  return 10000 * Math.pow(num / den, 1 / m1);
}

export const PqCurveChart: React.FC<Props> = ({ monitor, activeParams }) => {
  const { t } = useTranslation();

  const beforePeak =
    monitor.solver.edid_reported_peak_nits ??
    Math.max(monitor.dxgi.max_luminance, 250);
  const beforeMin = Math.max(monitor.dxgi.min_luminance, 0.0005);
  const afterPeak = activeParams.max_nits;
  const afterMin = Math.max(activeParams.min_nits, 0.0005);

  const W = 680;
  const H = 220;
  const padL = 54;
  const padR = 20;
  const padT = 18;
  const padB = 34;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  // Escala logarítmica no eixo Y: 0.001 nits (log10 = -3) até 2000 nits (log10 = 3.301)
  const minLog = -3.0;
  const maxLog = Math.log10(Math.max(2000, beforePeak * 1.15, afterPeak * 1.15));

  const mapX = (pq: number) => padL + pq * plotW;
  const mapY = (nits: number) => {
    const safe = Math.max(0.001, nits);
    const l = Math.log10(safe);
    const norm = Math.max(0, Math.min(1, (l - minLog) / (maxLog - minLog)));
    return padT + (1 - norm) * plotH;
  };

  const { refPath, beforePath, afterPath } = useMemo(() => {
    const samples = 90;
    const refPts: string[] = [];
    const beforePts: string[] = [];
    const afterPts: string[] = [];

    for (let i = 0; i <= samples; i++) {
      const pq = i / samples;
      const ideal = pqToNits(pq);

      // Antes: hard-clip no pico EDID/DXGI reportado e piso DXGI
      const beforeVal = Math.min(Math.max(ideal, beforeMin), beforePeak);

      // Depois: piso calibrado Min Nits + roll-off suave nos últimos 8% até Max Nits MHC2
      let afterVal = Math.max(ideal, afterMin);
      const knee = afterPeak * 0.88;
      if (afterVal > knee) {
        const excess = (afterVal - knee) / Math.max(afterPeak * 0.5, 1);
        afterVal = knee + (afterPeak - knee) * Math.tanh(excess);
      }
      afterVal = Math.min(afterVal, afterPeak);

      const x = mapX(pq).toFixed(1);
      refPts.push(`${i === 0 ? "M" : "L"}${x},${mapY(ideal).toFixed(1)}`);
      beforePts.push(`${i === 0 ? "M" : "L"}${x},${mapY(beforeVal).toFixed(1)}`);
      afterPts.push(`${i === 0 ? "M" : "L"}${x},${mapY(afterVal).toFixed(1)}`);
    }

    return {
      refPath: refPts.join(" "),
      beforePath: beforePts.join(" "),
      afterPath: afterPts.join(" "),
    };
  }, [beforeMin, beforePeak, afterMin, afterPeak, maxLog]);

  const yTicks = [0.005, 0.05, 0.5, 10, 100, 400, 1000];
  const xTicks = [0, 0.25, 0.5, 0.75, 1.0];

  return (
    <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3">
        <div>
          <h3 className="flex items-center gap-2 text-sm font-semibold uppercase tracking-wider text-zinc-200">
            <TrendingUp className="h-4 w-4 text-cyan-400" />
            {t("pqChart.title")}
          </h3>
          <p className="mt-0.5 text-xs text-zinc-500">{t("pqChart.subtitle")}</p>
        </div>

        <div className="flex flex-wrap items-center gap-3 text-[11px]">
          <span className="inline-flex items-center gap-1.5 text-amber-300">
            <span className="h-0.5 w-4 border-t-2 border-dashed border-amber-400" />
            {t("pqChart.before", { peak: Math.round(beforePeak) })}
          </span>
          <span className="inline-flex items-center gap-1.5 text-cyan-300">
            <span className="h-0.5 w-4 bg-cyan-400" />
            {t("pqChart.after", { peak: Math.round(afterPeak) })}
          </span>
        </div>
      </div>

      <div className="mt-3 overflow-x-auto">
        <svg
          viewBox={`0 0 ${W} ${H}`}
          className="h-52 w-full min-w-[520px] select-none"
          role="img"
          aria-label={t("pqChart.title")}
        >
          {/* Grade logarítmica Y */}
          {yTicks.map((tick) => {
            const y = mapY(tick);
            if (y < padT || y > padT + plotH) return null;
            return (
              <g key={tick}>
                <line
                  x1={padL}
                  y1={y}
                  x2={W - padR}
                  y2={y}
                  stroke="#1f2737"
                  strokeWidth="1"
                />
                <text
                  x={padL - 8}
                  y={y + 3}
                  textAnchor="end"
                  fill="#71717a"
                  fontSize="10"
                  fontFamily="JetBrains Mono, Consolas, monospace"
                >
                  {tick < 1 ? tick.toString() : tick}
                </text>
              </g>
            );
          })}

          {/* Grade X */}
          {xTicks.map((xt) => {
            const x = mapX(xt);
            return (
              <g key={xt}>
                <line
                  x1={x}
                  y1={padT}
                  x2={x}
                  y2={padT + plotH}
                  stroke="#171d2a"
                  strokeWidth="1"
                />
                <text
                  x={x}
                  y={H - 12}
                  textAnchor="middle"
                  fill="#71717a"
                  fontSize="10"
                  fontFamily="JetBrains Mono, Consolas, monospace"
                >
                  {Math.round(xt * 100)}%
                </text>
              </g>
            );
          })}

          {/* Curva ideal ST.2084 de referência */}
          <path
            d={refPath}
            fill="none"
            stroke="#3f3f46"
            strokeWidth="1"
            strokeDasharray="2 4"
          />

          {/* Linha horizontal SDR White */}
          <line
            x1={padL}
            y1={mapY(activeParams.sdr_content_brightness)}
            x2={W - padR}
            y2={mapY(activeParams.sdr_content_brightness)}
            stroke="#38bdf8"
            strokeOpacity="0.25"
            strokeWidth="1"
            strokeDasharray="3 3"
          />

          {/* Curva Antes (EDID/DXGI) */}
          <path
            d={beforePath}
            fill="none"
            stroke="#f59e0b"
            strokeWidth="2"
            strokeDasharray="6 4"
          />

          {/* Curva Depois (LumaSync MHC2) */}
          <path
            d={afterPath}
            fill="none"
            stroke="#22d3ee"
            strokeWidth="2.5"
          />

          {/* Labels de Eixo */}
          <text
            x={padL + plotW / 2}
            y={H - 1}
            textAnchor="middle"
            fill="#52525b"
            fontSize="9"
          >
            {t("pqChart.xAxis")}
          </text>
        </svg>
      </div>
    </section>
  );
};
