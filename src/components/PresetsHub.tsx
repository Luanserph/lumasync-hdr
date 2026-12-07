import React, { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Cloud,
  Download,
  ExternalLink,
  Film,
  Globe,
  RefreshCw,
  Save,
  ShieldCheck,
  Trash2,
  Upload,
  Wand2,
  Zap,
} from "lucide-react";
import { api } from "../api";
import type {
  CalibrationParameters,
  CommunityPreset,
  CommunityPresetsFile,
  MonitorDiagnostic,
  SavedPreset,
} from "../types";

const COMMUNITY_PRESETS_URL =
  "https://raw.githubusercontent.com/Luanserph/lumasync-hdr/main/community/presets.json";

interface Props {
  monitor: MonitorDiagnostic;
  activeParams: CalibrationParameters;
  customPresets: SavedPreset[];
  isApplying: boolean;
  onLoadParams: (params: CalibrationParameters, label: string) => void;
  onApplyParams: (params: CalibrationParameters) => Promise<boolean>;
  onCustomPresetsChange: (presets: SavedPreset[]) => void;
  onNotify: (type: "success" | "error", text: string) => void;
}

export const PresetsHub: React.FC<Props> = ({
  monitor,
  activeParams,
  customPresets,
  isApplying,
  onLoadParams,
  onApplyParams,
  onCustomPresetsChange,
  onNotify,
}) => {
  const { t } = useTranslation();
  const [community, setCommunity] = useState<CommunityPreset[]>([]);
  const [communitySource, setCommunitySource] = useState<"online" | "cache">(
    "cache"
  );
  const [loadingCommunity, setLoadingCommunity] = useState(false);
  const [filterByMonitor, setFilterByMonitor] = useState(true);
  const [newPresetName, setNewPresetName] = useState("");

  const edidId = monitor.edid?.edid_id ?? null;

  const quickPresets = useMemo(() => {
    const base = monitor.solver.recommended;
    return [
      {
        id: "reference",
        name: t("presets.quick.reference.name"),
        desc: t("presets.quick.reference.desc"),
        icon: ShieldCheck,
        accent: "text-emerald-400 border-emerald-500/30",
        params: {
          ...base,
          saturation_boost: Math.min(10, Math.round(base.saturation_boost * 0.5)),
          sdr_content_brightness: 200,
          sdr_gamma_fix: true,
        } as CalibrationParameters,
      },
      {
        id: "competitive",
        name: t("presets.quick.competitive.name"),
        desc: t("presets.quick.competitive.desc"),
        icon: Zap,
        accent: "text-amber-400 border-amber-500/30",
        params: {
          ...base,
          min_nits: Number(Math.max(0.0005, base.min_nits * 0.6).toFixed(4)),
          max_full_frame_nits: Math.min(
            base.max_nits,
            Math.round(base.max_full_frame_nits * 1.05)
          ),
          saturation_boost: Math.min(30, Math.round(base.saturation_boost + 10)),
          sdr_content_brightness: 240,
          sdr_gamma_fix: false,
        } as CalibrationParameters,
      },
      {
        id: "cinema",
        name: t("presets.quick.cinema.name"),
        desc: t("presets.quick.cinema.desc"),
        icon: Film,
        accent: "text-cyan-400 border-cyan-500/30",
        params: {
          ...base,
          sdr_content_brightness: 180,
          sdr_gamma_fix: true,
        } as CalibrationParameters,
      },
    ];
  }, [monitor.solver.recommended, t]);

  const fetchCommunityPresets = useCallback(async () => {
    setLoadingCommunity(true);
    try {
      const controller = new AbortController();
      const timeout = window.setTimeout(() => controller.abort(), 5000);
      const res = await fetch(COMMUNITY_PRESETS_URL, {
        signal: controller.signal,
        cache: "no-store",
      });
      window.clearTimeout(timeout);
      if (res.ok) {
        const text = await res.text();
        const parsed = JSON.parse(text) as CommunityPresetsFile;
        if (Array.isArray(parsed.presets)) {
          setCommunity(parsed.presets);
          setCommunitySource("online");
          await api.saveCommunityPresetsCache(text).catch(() => {});
          setLoadingCommunity(false);
          return;
        }
      }
      throw new Error("Fallback to cache");
    } catch {
      try {
        const fallbackTxt = await api.getCommunityPresetsFallback();
        const parsed = JSON.parse(fallbackTxt) as CommunityPresetsFile;
        setCommunity(parsed.presets ?? []);
        setCommunitySource("cache");
      } catch (err) {
        onNotify("error", String(err));
      }
    } finally {
      setLoadingCommunity(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void fetchCommunityPresets();
  }, [fetchCommunityPresets]);

  const displayedCommunity = useMemo(() => {
    if (!filterByMonitor || !edidId) return community;
    return community.filter(
      (p) => p.edid_id.toUpperCase() === edidId.toUpperCase()
    );
  }, [community, filterByMonitor, edidId]);

  const handleSaveCurrent = async () => {
    const label =
      newPresetName.trim() ||
      `${monitor.edid?.monitor_name || monitor.dxgi.friendly_name} (${Math.round(activeParams.max_nits)}n)`;
    const preset: SavedPreset = {
      id: `preset-${Date.now()}`,
      name: label,
      edid_id: edidId,
      author: "Local",
      description: null,
      params: activeParams,
    };
    try {
      const updated = await api.saveCustomPreset(preset);
      onCustomPresetsChange(updated);
      setNewPresetName("");
      onNotify("success", t("toasts.presetLoaded", { name: label }));
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleExportJson = async () => {
    const slug = edidId || "HDRMonitor";
    const preset: SavedPreset = {
      id: `export-${Date.now()}`,
      name: `${monitor.edid?.monitor_name || monitor.dxgi.friendly_name} Calibration`,
      edid_id: edidId,
      author: "LumaSync User",
      description: `Min ${activeParams.min_nits} / Max ${activeParams.max_nits} nits`,
      params: activeParams,
    };
    try {
      const saved = await api.exportPresetJson(
        preset,
        `LumaSync_${slug}_${Math.round(activeParams.max_nits)}nits.lumasync.json`
      );
      if (saved) {
        onNotify("success", t("toasts.exported", { path: saved }));
      }
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleImportJson = async () => {
    try {
      const imported = await api.importPresetJson();
      if (!imported) return;
      const updated = await api.saveCustomPreset({
        ...imported,
        id: imported.id || `import-${Date.now()}`,
      });
      onCustomPresetsChange(updated);
      onLoadParams(imported.params, imported.name);
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleShareGithubIssue = async () => {
    const monName = monitor.edid?.monitor_name || monitor.dxgi.friendly_name;
    const payload = {
      id: `comm-${(edidId || "monitor").toLowerCase()}-custom`,
      edid_id: edidId || "UNKNOWN",
      monitor_name: monName,
      title: `${monName} — ${Math.round(activeParams.max_nits)} nits Calibrated`,
      author: "@your-github-handle",
      description: `Calibrated with LumaSync HDR v1.1 (${monitor.solver.panel_type}, ${monitor.solver.dci_p3_coverage}% DCI-P3).`,
      params: activeParams,
    };
    const jsonBlock = JSON.stringify(payload, null, 2);
    try {
      await navigator.clipboard?.writeText(jsonBlock);
    } catch {
      // ignore clipboard errors
    }

    const title = encodeURIComponent(
      `[Community Preset] ${edidId || "EDID"} - ${monName}`
    );
    const body = encodeURIComponent(
      `### Monitor Preset Submission\n\n- **Monitor:** ${monName}\n- **EDID ID:** \`${edidId || "N/A"}\`\n- **GPU:** ${monitor.dxgi.adapter_name}\n\n\`\`\`json\n${jsonBlock}\n\`\`\`\n`
    );
    const url = `https://github.com/Luanserph/lumasync-hdr/issues/new?title=${title}&body=${body}`;
    try {
      await api.openExternalUrl(url);
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  return (
    <div className="space-y-5">
      {/* Presets Locais Rápidos */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="border-b border-zinc-800/80 pb-3.5">
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            {t("presets.quickTitle")}
          </h3>
          <p className="mt-1 text-xs text-zinc-400">{t("presets.subtitle")}</p>
        </div>

        <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-3">
          {quickPresets.map((qp) => {
            const Icon = qp.icon;
            return (
              <div
                key={qp.id}
                className="flex flex-col justify-between rounded-lg border border-zinc-800/80 bg-[#090c12] p-4"
              >
                <div>
                  <div className="flex items-center gap-2">
                    <Icon className={`h-4 w-4 ${qp.accent.split(" ")[0]}`} />
                    <span className="text-sm font-semibold text-zinc-100">
                      {qp.name}
                    </span>
                  </div>
                  <p className="mt-1.5 text-xs leading-relaxed text-zinc-400">
                    {qp.desc}
                  </p>
                  <div className="font-mono-tech mt-3 text-[11px] text-zinc-300">
                    {qp.params.min_nits}–{Math.round(qp.params.max_nits)} nits · +
                    {Math.round(qp.params.saturation_boost)}% sat · SDR{" "}
                    {Math.round(qp.params.sdr_content_brightness)}n
                  </div>
                </div>

                <div className="mt-4 flex gap-2">
                  <button
                    type="button"
                    onClick={() => onLoadParams(qp.params, qp.name)}
                    className="flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-800"
                  >
                    {t("presets.loadSliders")}
                  </button>
                  <button
                    type="button"
                    disabled={isApplying}
                    onClick={() => void onApplyParams(qp.params)}
                    className="inline-flex flex-1 items-center justify-center gap-1 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-3 py-1.5 text-xs font-semibold text-cyan-200 hover:bg-cyan-500/25 disabled:opacity-50"
                  >
                    <Wand2 className="h-3 w-3" />
                    {t("presets.applyNow")}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* Meus Presets + Import / Export .lumasync.json + Compartilhar GitHub */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800/80 pb-3.5">
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            {t("presets.ioTitle")}
          </h3>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => void handleImportJson()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-800"
            >
              <Upload className="h-3.5 w-3.5 text-cyan-400" />
              {t("presets.importJson")}
            </button>
            <button
              type="button"
              onClick={() => void handleExportJson()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-800"
            >
              <Download className="h-3.5 w-3.5 text-cyan-400" />
              {t("presets.exportJson")}
            </button>
            <button
              type="button"
              onClick={() => void handleShareGithubIssue()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs font-semibold text-amber-200 hover:bg-amber-500/25"
            >
              <ExternalLink className="h-3.5 w-3.5" />
              {t("presets.shareGithub")}
            </button>
          </div>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          <input
            type="text"
            value={newPresetName}
            onChange={(e) => setNewPresetName(e.target.value)}
            placeholder={`${monitor.edid?.monitor_name || monitor.dxgi.friendly_name} Custom`}
            className="min-w-[220px] flex-1 rounded-lg border border-zinc-800 bg-[#090c12] px-3 py-2 text-xs text-zinc-100 outline-none focus:border-cyan-500/50"
          />
          <button
            type="button"
            onClick={() => void handleSaveCurrent()}
            className="inline-flex items-center gap-1.5 rounded-lg bg-cyan-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-cyan-400"
          >
            <Save className="h-3.5 w-3.5" />
            {t("presets.saveCurrent")}
          </button>
        </div>

        {customPresets.length > 0 && (
          <div className="mt-3 space-y-2">
            {customPresets.map((cp) => (
              <div
                key={cp.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-zinc-800/80 bg-[#090c12] px-3.5 py-2.5 text-xs"
              >
                <div>
                  <span className="font-semibold text-zinc-100">{cp.name}</span>
                  <span className="font-mono-tech ml-2 text-[11px] text-zinc-400">
                    {cp.params.min_nits}–{Math.round(cp.params.max_nits)} nits · +
                    {Math.round(cp.params.saturation_boost)}%
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => onLoadParams(cp.params, cp.name)}
                    className="rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-[11px] text-zinc-200 hover:bg-zinc-800"
                  >
                    {t("presets.loadSliders")}
                  </button>
                  <button
                    type="button"
                    disabled={isApplying}
                    onClick={() => void onApplyParams(cp.params)}
                    className="rounded border border-cyan-500/40 bg-cyan-500/15 px-2.5 py-1 text-[11px] font-semibold text-cyan-200 hover:bg-cyan-500/25"
                  >
                    {t("presets.applyNow")}
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void api
                        .deleteCustomPreset(cp.id)
                        .then(onCustomPresetsChange)
                    }
                    className="rounded border border-rose-500/30 bg-rose-500/10 p-1 text-rose-300 hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Presets da Comunidade (GitHub + Cache Local) */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3.5">
          <div className="flex items-center gap-2">
            <Globe className="h-4 w-4 text-cyan-400" />
            <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
              {t("presets.communityTitle")}
            </h3>
            <span className="inline-flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 px-2 py-0.5 text-[10px] text-zinc-300">
              <Cloud className="h-3 w-3 text-cyan-400" />
              {communitySource === "online"
                ? t("presets.sourceOnline")
                : t("presets.sourceCache")}
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {edidId && (
              <button
                type="button"
                onClick={() => setFilterByMonitor(true)}
                className={`rounded-lg px-2.5 py-1 text-xs font-medium ${
                  filterByMonitor
                    ? "bg-cyan-500/20 text-cyan-200 border border-cyan-500/40"
                    : "bg-zinc-900 text-zinc-400 border border-zinc-800"
                }`}
              >
                {t("presets.filterMine", { edid: edidId })}
              </button>
            )}
            <button
              type="button"
              onClick={() => setFilterByMonitor(false)}
              className={`rounded-lg px-2.5 py-1 text-xs font-medium ${
                !filterByMonitor || !edidId
                  ? "bg-cyan-500/20 text-cyan-200 border border-cyan-500/40"
                  : "bg-zinc-900 text-zinc-400 border border-zinc-800"
              }`}
            >
              {t("presets.filterAll", { count: community.length })}
            </button>
            <button
              type="button"
              onClick={() => void fetchCommunityPresets()}
              disabled={loadingCommunity}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800"
            >
              <RefreshCw
                className={`h-3 w-3 ${loadingCommunity ? "animate-spin text-cyan-400" : ""}`}
              />
              {t("presets.refreshCommunity")}
            </button>
          </div>
        </div>

        {displayedCommunity.length === 0 ? (
          <p className="mt-4 text-xs text-zinc-500">
            {t("presets.noCommunityMatch", { edid: edidId || "N/A" })}
          </p>
        ) : (
          <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-2">
            {displayedCommunity.map((item) => (
              <div
                key={item.id}
                className="flex flex-col justify-between rounded-lg border border-zinc-800/80 bg-[#090c12] p-4"
              >
                <div>
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-sm font-semibold text-zinc-100">
                      {item.title}
                    </span>
                    <span className="font-mono-tech rounded border border-cyan-500/30 bg-cyan-500/10 px-2 py-0.5 text-[10px] text-cyan-300">
                      {item.edid_id}
                    </span>
                  </div>
                  <div className="mt-0.5 text-[11px] text-zinc-500">
                    {item.monitor_name} · {item.author}
                  </div>
                  <p className="mt-2 text-xs leading-relaxed text-zinc-400">
                    {item.description}
                  </p>
                  <div className="font-mono-tech mt-2.5 text-[11px] text-zinc-300">
                    {item.params.min_nits}–{Math.round(item.params.max_nits)} nits
                    (FF {Math.round(item.params.max_full_frame_nits)}) · +
                    {Math.round(item.params.saturation_boost)}% sat
                  </div>
                </div>

                <div className="mt-3.5 flex gap-2">
                  <button
                    type="button"
                    onClick={() => onLoadParams(item.params, item.title)}
                    className="flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-800"
                  >
                    {t("presets.loadSliders")}
                  </button>
                  <button
                    type="button"
                    disabled={isApplying}
                    onClick={() => void onApplyParams(item.params)}
                    className="inline-flex flex-1 items-center justify-center gap-1 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-3 py-1.5 text-xs font-semibold text-cyan-200 hover:bg-cyan-500/25 disabled:opacity-50"
                  >
                    <Wand2 className="h-3 w-3" />
                    {t("presets.applyNow")}
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
