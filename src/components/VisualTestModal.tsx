import React, { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  Contrast,
  ExternalLink,
  Loader2,
  Palette,
  Sun,
  Wand2,
  X,
} from "lucide-react";
import { api } from "../api";
import type { CalibrationParameters } from "../types";

interface Props {
  open: boolean;
  displayId: string;
  params: CalibrationParameters;
  isApplying: boolean;
  onChange: (next: CalibrationParameters) => void;
  onApply: () => Promise<boolean>;
  onClose: () => void;
}

type TestTab = "white_clip" | "black_detail" | "gamut";

const WHITE_RATIOS = [0.75, 0.82, 0.88, 0.93, 0.96, 0.99, 1.02, 1.08];
const BLACK_DELTAS = [0.0, 0.005, 0.015, 0.04, 0.1, 0.25, 0.6, 1.5];
const GAMUT_LABELS = [
  "Vermelho",
  "Verde",
  "Azul",
  "Ciano",
  "Magenta",
  "Amarelo",
];

export const VisualTestModal: React.FC<Props> = ({
  open,
  displayId,
  params,
  isApplying,
  onChange,
  onApply,
  onClose,
}) => {
  const [tab, setTab] = useState<TestTab>("white_clip");
  const [hdrImageUrl, setHdrImageUrl] = useState<string | null>(null);
  const [renderError, setRenderError] = useState<string | null>(null);
  const [nativeError, setNativeError] = useState<string | null>(null);
  const [justApplied, setJustApplied] = useState(false);

  const handleCloseAll = () => {
    void api.closeNativeHdrTestWindow().catch(() => {});
    onClose();
  };

  // Fechar ao pressionar ESC
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        void api.closeNativeHdrTestWindow().catch(() => {});
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  // Fecha janela nativa DXGI HDR10 ao fechar o modal
  useEffect(() => {
    if (!open) {
      void api.closeNativeHdrTestWindow().catch(() => {});
    }
  }, [open]);

  // Abre/atualiza a janela nativa DXGI HDR10 (R10G10B10A2_UNORM + G2084_NONE_P2020) em tempo real
  useEffect(() => {
    if (!open || !displayId) return;
    let cancelled = false;

    const timer = window.setTimeout(() => {
      api
        .openNativeHdrTestWindow(
          displayId,
          tab,
          params.min_nits,
          params.max_nits,
          params.saturation_boost,
          params.sdr_content_brightness
        )
        .then(() => {
          if (!cancelled) setNativeError(null);
        })
        .catch((err) => {
          if (!cancelled) setNativeError(String(err));
        });
    }, 25);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    open,
    displayId,
    tab,
    params.min_nits,
    params.max_nits,
    params.saturation_boost,
    params.sdr_content_brightness,
  ]);

  // Limpa badge de confirmação ao editar sliders ou reabrir modal
  useEffect(() => {
    setJustApplied(false);
  }, [
    open,
    params.min_nits,
    params.max_nits,
    params.max_full_frame_nits,
    params.saturation_boost,
    params.sdr_content_brightness,
  ]);

  // Gera em memória o PNG RGB 16-bit com chunk cICP [9, 16, 0, 1] (BT.2020 / ST.2084 PQ)
  useEffect(() => {
    if (!open) return;
    let cancelled = false;

    const timer = window.setTimeout(() => {
      api
        .renderHdrTestPattern(
          tab,
          params.min_nits,
          params.max_nits,
          params.saturation_boost,
          params.sdr_content_brightness
        )
        .then((dataUrl) => {
          if (!cancelled) {
            setHdrImageUrl(dataUrl);
            setRenderError(null);
          }
        })
        .catch((err) => {
          if (!cancelled) {
            setRenderError(String(err));
          }
        });
    }, 35);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    open,
    tab,
    params.min_nits,
    params.max_nits,
    params.saturation_boost,
    params.sdr_content_brightness,
  ]);

  const handleApplyClick = async () => {
    const ok = await onApply();
    if (ok) {
      setJustApplied(true);
      window.setTimeout(() => setJustApplied(false), 3500);
    }
  };

  const whiteLabels = useMemo(
    () =>
      WHITE_RATIOS.map((r) => {
        const nits = Math.round(params.max_nits * r);
        return {
          pct: Math.round(r * 100),
          nits,
        };
      }),
    [params.max_nits]
  );

  const blackLabels = useMemo(
    () =>
      BLACK_DELTAS.map((d) => {
        const nits = params.min_nits + d;
        return {
          delta: d === 0 ? "Piso" : `+${d.toFixed(d < 0.1 ? 3 : 2)}`,
          nits: nits < 0.1 ? nits.toFixed(4) : nits.toFixed(3),
        };
      }),
    [params.min_nits]
  );

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-black">
      {/* Cabeçalho compacto sem overflow horizontal */}
      <header className="flex w-full shrink-0 flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-[#0b0e14] px-4 py-2.5">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="font-mono-tech shrink-0 rounded bg-cyan-500/20 px-2 py-0.5 text-[11px] font-semibold text-cyan-300">
            DXGI HDR10 NATIVO (R10G10B10A2 · PQ)
          </span>
          <button
            type="button"
            onClick={() => {
              void api
                .openNativeHdrTestWindow(
                  displayId,
                  tab,
                  params.min_nits,
                  params.max_nits,
                  params.saturation_boost,
                  params.sdr_content_brightness
                )
                .then(() => setNativeError(null))
                .catch((err) => setNativeError(String(err)));
            }}
            className="inline-flex shrink-0 items-center gap-1 rounded border border-cyan-500/35 bg-cyan-500/10 px-2 py-0.5 text-[10px] font-medium text-cyan-200 hover:bg-cyan-500/20"
            title="Reabrir ou trazer para frente a janela nativa Direct3D 11 / DXGI HDR10"
          >
            <ExternalLink className="h-3 w-3" />
            Janela Nativa HDR10
          </button>
          {nativeError && (
            <span className="truncate text-[10px] text-amber-300">
              Fallback PNG 16-bit ({nativeError})
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setTab("white_clip")}
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition ${
              tab === "white_clip"
                ? "bg-zinc-100 text-zinc-950"
                : "bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
            }`}
          >
            <Sun className="h-3.5 w-3.5" />
            Clipping Branco
          </button>
          <button
            type="button"
            onClick={() => setTab("black_detail")}
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition ${
              tab === "black_detail"
                ? "bg-zinc-100 text-zinc-950"
                : "bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
            }`}
          >
            <Contrast className="h-3.5 w-3.5" />
            Detalhes Preto
          </button>
          <button
            type="button"
            onClick={() => setTab("gamut")}
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition ${
              tab === "gamut"
                ? "bg-zinc-100 text-zinc-950"
                : "bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
            }`}
          >
            <Palette className="h-3.5 w-3.5" />
            Saturação
          </button>

          <button
            type="button"
            onClick={handleCloseAll}
            className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-xs font-semibold text-rose-100 transition hover:bg-rose-500/25"
          >
            <X className="h-3.5 w-3.5" />
            Fechar (ESC)
          </button>
        </div>
      </header>

      {/* Viewport HDR Real via <img> PNG 16-bit com chunk cICP */}
      <div className="relative flex min-h-0 flex-1 flex-col items-center justify-center bg-black p-3">
        <div className="relative h-full w-full max-w-6xl overflow-hidden rounded-lg border border-zinc-800 bg-black">
          {renderError ? (
            <div className="flex h-full items-center justify-center p-6 text-xs text-rose-300">
              Erro ao gerar padrão HDR PNG 16-bit: {renderError}
            </div>
          ) : hdrImageUrl ? (
            <img
              src={hdrImageUrl}
              alt={`Padrão HDR10 PQ 16-bit (${tab})`}
              className="block h-full w-full select-none object-fill"
              style={{ imageRendering: "pixelated" }}
              draggable={false}
            />
          ) : (
            <div className="flex h-full items-center justify-center gap-2 text-xs text-zinc-400">
              <Loader2 className="h-4 w-4 animate-spin text-cyan-400" />
              Gerando padrão PNG 16-bit PQ ST.2084...
            </div>
          )}

          {/* Legendas sobrepostas fora das áreas centrais de medição */}
          {tab === "white_clip" && (
            <>
              <div className="pointer-events-none absolute inset-x-[5%] top-[46%] grid grid-cols-4 gap-2 text-center">
                {whiteLabels.slice(0, 4).map((item) => (
                  <div
                    key={item.pct}
                    className="font-mono-tech rounded bg-black/75 px-1.5 py-0.5 text-[10px] text-zinc-100"
                  >
                    {item.pct}% · {item.nits} nits
                  </div>
                ))}
              </div>
              <div className="pointer-events-none absolute inset-x-[5%] bottom-2 grid grid-cols-4 gap-2 text-center">
                {whiteLabels.slice(4, 8).map((item) => (
                  <div
                    key={item.pct}
                    className="font-mono-tech rounded bg-black/75 px-1.5 py-0.5 text-[10px] text-zinc-100"
                  >
                    {item.pct}% · {item.nits} nits
                  </div>
                ))}
              </div>
            </>
          )}

          {tab === "black_detail" && (
            <>
              <div className="pointer-events-none absolute inset-x-[5%] top-[46%] grid grid-cols-4 gap-2 text-center">
                {blackLabels.slice(0, 4).map((item, i) => (
                  <div
                    key={i}
                    className="font-mono-tech rounded bg-zinc-950/90 px-1.5 py-0.5 text-[10px] text-zinc-300"
                  >
                    {item.delta} · {item.nits} nits
                  </div>
                ))}
              </div>
              <div className="pointer-events-none absolute inset-x-[5%] bottom-2 grid grid-cols-4 gap-2 text-center">
                {blackLabels.slice(4, 8).map((item, i) => (
                  <div
                    key={i}
                    className="font-mono-tech rounded bg-zinc-950/90 px-1.5 py-0.5 text-[10px] text-zinc-300"
                  >
                    {item.delta} · {item.nits} nits
                  </div>
                ))}
              </div>
            </>
          )}

          {tab === "gamut" && (
            <>
              <div className="pointer-events-none absolute inset-x-[5%] top-2 flex justify-between text-[10px] text-zinc-300">
                <span className="font-mono-tech rounded bg-black/80 px-2 py-0.5">
                  Rampa Neutra PQ (0 → {Math.round(params.sdr_content_brightness)} nits)
                </span>
                <span className="font-mono-tech rounded bg-black/80 px-2 py-0.5 text-amber-300">
                  BT.2020 Matriz 3×3 (+{Math.round(params.saturation_boost)}%)
                </span>
              </div>
              <div className="pointer-events-none absolute inset-x-[5%] bottom-2 grid grid-cols-6 gap-2 text-center">
                {GAMUT_LABELS.map((label) => (
                  <div
                    key={label}
                    className="font-mono-tech rounded bg-black/80 px-1 py-0.5 text-[10px] text-zinc-200"
                  >
                    {label}
                  </div>
                ))}
              </div>
            </>
          )}
        </div>
      </div>

      {/* Rodapé com sliders ao vivo + Botão "Aplicar no Windows (MHC2)" */}
      <footer className="shrink-0 border-t border-zinc-800 bg-[#0b0e14] px-5 py-3">
        <div className="mx-auto max-w-6xl space-y-2.5">
          <div className="text-[11px] text-zinc-400">
            {tab === "white_clip"
              ? `Imagem PNG 16-bit PQ em ${Math.round(params.max_nits)} nits reais. Ajuste Max Nits até que o bloco 100% se funda ao entorno branco e os blocos abaixo continuem visíveis.`
              : tab === "black_detail"
                ? `Piso de preto em ${params.min_nits.toFixed(4)} nits PQ reais. Ajuste Min Nits até preservar detalhes escuros sem elevar o preto absoluto.`
                : `Amostras BT.2020 em ${Math.round(params.sdr_content_brightness)} nits (topo) e ${Math.round(params.max_nits * 0.7)} nits HDR (base). A rampa neutra deve permanecer sem tint.`}
          </div>

          <div className="grid grid-cols-1 items-end gap-4 md:grid-cols-4">
            <div>
              <div className="mb-1 flex justify-between text-xs">
                <span className="text-zinc-400">Min Nits</span>
                <span className="font-mono-tech text-cyan-300">
                  {params.min_nits.toFixed(4)} nits
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={0.6}
                step={0.0005}
                value={params.min_nits}
                onChange={(e) =>
                  onChange({ ...params, min_nits: Number(e.target.value) })
                }
                className="luma-slider w-full"
              />
            </div>

            <div>
              <div className="mb-1 flex justify-between text-xs">
                <span className="text-zinc-400">Max Nits</span>
                <span className="font-mono-tech text-cyan-300">
                  {Math.round(params.max_nits)} nits
                </span>
              </div>
              <input
                type="range"
                min={250}
                max={2000}
                step={10}
                value={params.max_nits}
                onChange={(e) => {
                  const max = Number(e.target.value);
                  onChange({
                    ...params,
                    max_nits: max,
                    max_full_frame_nits: Math.min(
                      params.max_full_frame_nits,
                      max
                    ),
                  });
                }}
                className="luma-slider w-full"
              />
            </div>

            <div>
              <div className="mb-1 flex justify-between text-xs">
                <span className="text-zinc-400">Saturação HDR</span>
                <span className="font-mono-tech text-amber-300">
                  +{Math.round(params.saturation_boost)}%
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={100}
                step={1}
                value={params.saturation_boost}
                onChange={(e) =>
                  onChange({
                    ...params,
                    saturation_boost: Number(e.target.value),
                  })
                }
                className="luma-slider w-full"
              />
            </div>

            <div>
              <button
                type="button"
                disabled={isApplying}
                onClick={() => void handleApplyClick()}
                className={`inline-flex w-full items-center justify-center gap-2 rounded-lg border px-3.5 py-2 text-xs font-semibold transition-all disabled:cursor-not-allowed disabled:opacity-60 ${
                  justApplied
                    ? "border-emerald-400/50 bg-emerald-500/20 text-emerald-100"
                    : "border-cyan-400/50 bg-cyan-500/20 text-cyan-100 hover:bg-cyan-500/30"
                }`}
              >
                {isApplying ? (
                  <>
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    Aplicando MHC2...
                  </>
                ) : justApplied ? (
                  <>
                    <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />
                    Aplicado no Windows!
                  </>
                ) : (
                  <>
                    <Wand2 className="h-3.5 w-3.5" />
                    Aplicar no Windows (MHC2)
                  </>
                )}
              </button>
            </div>
          </div>
        </div>
      </footer>
    </div>
  );
};
