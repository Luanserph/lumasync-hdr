import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Database,
  Download,
  History,
  RotateCcw,
  ShieldCheck,
} from "lucide-react";
import type {
  CalibrationParameters,
  MonitorDiagnostic,
  PanelPreset,
} from "../types";

interface Props {
  monitor: MonitorDiagnostic;
  presets: PanelPreset[];
  isRestoring: boolean;
  isExporting: boolean;
  onExportIcm: () => void;
  onRestoreOriginal: () => void;
  onLoadPreset: (params: CalibrationParameters, presetName: string) => void;
}

export const ProfilesBackupPanel: React.FC<Props> = ({
  monitor,
  presets,
  isRestoring,
  isExporting,
  onExportIcm,
  onRestoreOriginal,
  onLoadPreset,
}) => {
  const { t } = useTranslation();
  const [showPresets, setShowPresets] = useState(false);
  const { wcs, backup } = monitor;

  return (
    <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3.5">
        <div className="flex items-center gap-2.5">
          <ShieldCheck className="h-4 w-4 text-emerald-400" />
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            {t("backup.title")}
          </h3>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setShowPresets((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700/80 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-300 transition hover:border-zinc-600 hover:text-zinc-100"
          >
            <Database className="h-3.5 w-3.5 text-cyan-400" />
            {showPresets
              ? t("backup.hideDb")
              : t("backup.showDb", { count: presets.length })}
          </button>

          <button
            type="button"
            disabled={isExporting}
            onClick={onExportIcm}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-semibold text-zinc-100 transition hover:border-cyan-500/40 hover:bg-zinc-800 disabled:opacity-50"
          >
            <Download className="h-3.5 w-3.5 text-cyan-400" />
            {isExporting ? t("backup.exporting") : t("backup.exportIcm")}
          </button>

          <button
            type="button"
            disabled={isRestoring}
            onClick={onRestoreOriginal}
            className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-500/10 px-3 py-1.5 text-xs font-semibold text-rose-200 transition hover:bg-rose-500/20 disabled:opacity-50"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            {isRestoring ? t("backup.restoring") : t("backup.restore")}
          </button>
        </div>
      </div>

      {/* Estado WCS Atual + Backup Protegido (app_state.json) */}
      <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-2">
        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-zinc-500">
            <span>Perfil HDR Padrão (Windows WCS)</span>
            <span className="font-mono-tech text-[10px] text-emerald-400">
              Escopo: {wcs.scope}
            </span>
          </div>
          <div className="font-mono-tech mt-1.5 truncate text-xs font-semibold text-cyan-200">
            {wcs.active_hdr_profile ??
              "Padrão de fábrica do Windows (nenhum ICC HDR)"}
          </div>
          {wcs.associated_profiles.length > 0 && (
            <div className="mt-2 flex flex-wrap gap-1.5">
              {wcs.associated_profiles.map((p) => (
                <span
                  key={p}
                  className="font-mono-tech rounded border border-zinc-800 bg-zinc-900/90 px-2 py-0.5 text-[10px] text-zinc-400"
                >
                  {p}
                </span>
              ))}
            </div>
          )}
        </div>

        <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
          <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-zinc-500">
            <span className="inline-flex items-center gap-1.5">
              <History className="h-3.5 w-3.5" />
              Snapshot Protegido (app_state.json)
            </span>
            {backup?.hdr_brightness_managed && (
              <span className="rounded border border-cyan-500/30 bg-cyan-500/10 px-1.5 py-0.5 text-[10px] font-medium text-cyan-300">
                Watcher OSD Ativo
              </span>
            )}
          </div>
          {backup ? (
            <div className="mt-1.5 space-y-1 text-xs">
              <div className="text-zinc-300">
                Perfil original de fábrica:{" "}
                <span className="font-mono-tech text-zinc-100">
                  {backup.original_hdr_profile ??
                    "Padrão de fábrica Windows (sem ICC)"}
                </span>
              </div>
              <div className="text-zinc-300">
                Brilho OSD original salvo:{" "}
                <span className="font-mono-tech text-zinc-100">
                  {backup.original_osd_brightness !== null
                    ? `${backup.original_osd_brightness}% (restaurado ao sair do HDR)`
                    : "Não capturado (DDC bloqueado)"}
                </span>
              </div>
              {backup.installed_profile_name && (
                <div className="font-mono-tech truncate text-[11px] text-zinc-500">
                  Último LumaSync: {backup.installed_profile_name}
                </div>
              )}
            </div>
          ) : (
            <p className="mt-1.5 text-xs text-zinc-500">
              Ao calibrar, o LumaSync protege automaticamente o perfil HDR
              anterior e o brilho OSD original em{" "}
              <code className="font-mono-tech text-zinc-400">
                app_state.json
              </code>
              .
            </p>
          )}
        </div>
      </div>

      {/* Tabela Opcional do Banco de Painéis Calibrados */}
      {showPresets && (
        <div className="mt-4 overflow-hidden rounded-lg border border-zinc-800/80 bg-[#090c12]">
          <div className="max-h-60 overflow-y-auto">
            <table className="w-full text-left text-xs">
              <thead className="sticky top-0 bg-zinc-900/95 text-[10px] uppercase tracking-wider text-zinc-400">
                <tr>
                  <th className="px-3 py-2">EDID ID</th>
                  <th className="px-3 py-2">Monitor</th>
                  <th className="px-3 py-2">Painel</th>
                  <th className="px-3 py-2 text-right">DCI-P3</th>
                  <th className="px-3 py-2 text-right">Min / Peak / FF</th>
                  <th className="px-3 py-2 text-right">Ação</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-zinc-800/70">
                {presets.map((p) => (
                  <tr
                    key={p.edid_id}
                    className="transition hover:bg-zinc-900/50"
                  >
                    <td className="font-mono-tech px-3 py-2 text-cyan-300">
                      {p.edid_id}
                    </td>
                    <td className="px-3 py-2 font-medium text-zinc-200">
                      {p.brand} {p.model}
                    </td>
                    <td className="px-3 py-2 text-zinc-400">{p.panel_type}</td>
                    <td className="font-mono-tech px-3 py-2 text-right text-zinc-300">
                      {p.dci_p3_coverage}%
                    </td>
                    <td className="font-mono-tech px-3 py-2 text-right text-zinc-300">
                      {p.real_min_nits} / {p.real_max_nits} /{" "}
                      {p.real_max_full_frame_nits}
                    </td>
                    <td className="px-3 py-2 text-right">
                      <button
                        type="button"
                        onClick={() =>
                          onLoadPreset(
                            {
                              min_nits: p.real_min_nits,
                              max_nits: p.real_max_nits,
                              max_full_frame_nits: p.real_max_full_frame_nits,
                              saturation_boost: p.recommended_saturation_boost,
                              sdr_content_brightness:
                                p.recommended_sdr_brightness,
                              sdr_gamma_fix: true,
                            },
                            `${p.brand} ${p.model}`
                          )
                        }
                        className="rounded border border-cyan-500/35 bg-cyan-500/10 px-2 py-0.5 text-[11px] font-medium text-cyan-300 hover:bg-cyan-500/20"
                      >
                        Carregar
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </section>
  );
};
