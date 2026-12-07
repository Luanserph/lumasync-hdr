import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  Calculator,
  FolderOpen,
  Gamepad2,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { api } from "../api";
import type {
  CalibrationParameters,
  GameProfile,
  GameWatcherEvent,
  RunningProcessInfo,
  SavedPreset,
} from "../types";

interface Props {
  activeParams: CalibrationParameters;
  games: GameProfile[];
  customPresets: SavedPreset[];
  activeGame: GameWatcherEvent | null;
  onGamesChange: (games: GameProfile[]) => void;
  onNotify: (type: "success" | "error", text: string) => void;
}

function nitsToPq(nits: number): number {
  if (nits <= 0) return 0;
  const l = Math.min(1, nits / 10000);
  const m1 = 0.1593017578125;
  const m2 = 78.84375;
  const c1 = 0.8359375;
  const c2 = 18.8515625;
  const c3 = 18.6875;
  const lm1 = Math.pow(l, m1);
  return Math.pow((c1 + c2 * lm1) / (1 + c3 * lm1), m2);
}

export const GamingHub: React.FC<Props> = ({
  activeParams,
  games,
  customPresets,
  activeGame,
  onGamesChange,
  onNotify,
}) => {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [exeName, setExeName] = useState("");
  const [exePath, setExePath] = useState<string | null>(null);
  const [autoEnableHdr, setAutoEnableHdr] = useState(true);
  const [revertHdrOnExit, setRevertHdrOnExit] = useState(true);
  const [presetId, setPresetId] = useState<string>("");
  const [processes, setProcesses] = useState<RunningProcessInfo[]>([]);
  const [loadingProcs, setLoadingProcs] = useState(false);

  const loadProcesses = async () => {
    setLoadingProcs(true);
    try {
      const list = await api.listRunningProcesses();
      setProcesses(list);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setLoadingProcs(false);
    }
  };

  useEffect(() => {
    void loadProcesses();
  }, []);

  const handleBrowseExe = async () => {
    const picked = await api.pickExecutableFile();
    if (!picked) return;
    setExePath(picked);
    const parts = picked.split(/[\\/]/);
    const file = parts[parts.length - 1] || picked;
    setExeName(file);
    if (!name.trim()) {
      setName(file.replace(/\.exe$/i, ""));
    }
  };

  const handleSaveGame = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanExe = exeName.trim();
    if (!cleanExe) return;
    const cleanName = name.trim() || cleanExe.replace(/\.exe$/i, "");

    const profile: GameProfile = {
      id: `game-${Date.now()}`,
      name: cleanName,
      exe_name: cleanExe.toLowerCase().endsWith(".exe")
        ? cleanExe
        : `${cleanExe}.exe`,
      exe_path: exePath,
      auto_enable_hdr: autoEnableHdr,
      revert_hdr_on_exit: revertHdrOnExit,
      preset_id: presetId || null,
      enabled: true,
    };

    try {
      const updated = await api.upsertGame(profile);
      onGamesChange(updated);
      setName("");
      setExeName("");
      setExePath(null);
      setPresetId("");
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleToggleGameField = async (
    game: GameProfile,
    patch: Partial<GameProfile>
  ) => {
    try {
      const updated = await api.upsertGame({ ...game, ...patch });
      onGamesChange(updated);
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleDeleteGame = async (id: string) => {
    try {
      const updated = await api.removeGame(id);
      onGamesChange(updated);
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  // Calculadora In-Game baseada em min_nits / max_nits / sdr_content_brightness ativos
  const calc = useMemo(() => {
    const minN = Math.max(0, activeParams.min_nits);
    const maxN = Math.max(120, activeParams.max_nits);
    const sdrN = Math.max(80, activeParams.sdr_content_brightness);

    const pqPeak100 = Math.round(nitsToPq(maxN) * 100);
    const linear100 = Math.min(100, Math.round((maxN / 4000) * 100));
    const blackStep100 = Number(Math.min(10, minN * 10).toFixed(1));

    const peakEv = Math.log2(maxN / 100);
    const sdrEv = Math.log2(sdrN / 100);
    const drStops = Math.log2(maxN / Math.max(minN, 0.005));

    return {
      minN,
      maxN: Math.round(maxN),
      sdrN: Math.round(sdrN),
      paperRatio: (maxN / sdrN).toFixed(2),
      pqPeak100,
      linear100,
      blackStep100,
      peakEv: `${peakEv >= 0 ? "+" : ""}${peakEv.toFixed(2)} EV`,
      sdrEv: `${sdrEv >= 0 ? "+" : ""}${sdrEv.toFixed(2)} EV`,
      drStops: `${drStops.toFixed(1)} stops`,
    };
  }, [activeParams]);

  return (
    <div className="space-y-5">
      {/* Banner de jogo ativo */}
      {activeGame && activeGame.kind === "launched" && (
        <div className="flex items-center gap-2.5 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-4 py-3 text-xs font-medium text-emerald-200">
          <Activity className="h-4 w-4 animate-pulse text-emerald-400" />
          {t("gaming.activeGameBanner", {
            name: activeGame.game_name,
            exe: activeGame.exe_name,
          })}
        </div>
      )}

      {/* Calculadora de Calibração In-Game */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800/80 pb-3.5">
          <div>
            <h3 className="flex items-center gap-2 text-sm font-semibold uppercase tracking-wider text-zinc-200">
              <Calculator className="h-4 w-4 text-cyan-400" />
              {t("gaming.calcTitle")}
            </h3>
            <p className="mt-1 text-xs text-zinc-400">
              {t("gaming.calcSubtitle", {
                min: calc.minN.toFixed(4),
                max: calc.maxN,
                sdr: calc.sdrN,
              })}
            </p>
          </div>
          <span className="font-mono-tech rounded border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] text-emerald-300">
            {t("gaming.watcherActive")}
          </span>
        </div>

        <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <div className="rounded-lg border border-cyan-500/25 bg-[#090c12] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-cyan-300">
              {t("gaming.directNits")}
            </div>
            <div className="font-mono-tech mt-2 space-y-1 text-xs text-zinc-200">
              <div className="flex justify-between">
                <span className="text-zinc-500">Peak Luminance:</span>
                <span className="font-semibold text-cyan-200">
                  {calc.maxN} nits
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Min / Black:</span>
                <span>{calc.minN < 0.01 ? calc.minN.toFixed(4) : calc.minN.toFixed(2)}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">UI / Midpoint:</span>
                <span>{calc.sdrN} nits</span>
              </div>
            </div>
            <div className="mt-2 text-[10px] text-zinc-500">
              {t("gaming.directNitsHint")}
            </div>
          </div>

          <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-200">
              {t("gaming.paperWhite")}
            </div>
            <div className="font-mono-tech mt-2 space-y-1 text-xs text-zinc-200">
              <div className="flex justify-between">
                <span className="text-zinc-500">Paper White:</span>
                <span className="font-semibold text-zinc-100">
                  {calc.sdrN} nits
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Peak Brightness:</span>
                <span>{calc.maxN} nits</span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Headroom:</span>
                <span className="text-amber-300">×{calc.paperRatio}</span>
              </div>
            </div>
            <div className="mt-2 text-[10px] text-zinc-500">
              {t("gaming.paperWhiteHint")}
            </div>
          </div>

          <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-200">
              {t("gaming.scale100")}
            </div>
            <div className="font-mono-tech mt-2 space-y-1 text-xs text-zinc-200">
              <div className="flex justify-between">
                <span className="text-zinc-500">PQ 0–100:</span>
                <span className="font-semibold text-cyan-200">
                  {calc.pqPeak100} / 100
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Linear (4000):</span>
                <span>{calc.linear100} / 100</span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Black Step:</span>
                <span>{calc.blackStep100}</span>
              </div>
            </div>
            <div className="mt-2 text-[10px] text-zinc-500">
              {t("gaming.scale100Hint")}
            </div>
          </div>

          <div className="rounded-lg border border-zinc-800/80 bg-[#090c12] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-200">
              {t("gaming.evStops")}
            </div>
            <div className="font-mono-tech mt-2 space-y-1 text-xs text-zinc-200">
              <div className="flex justify-between">
                <span className="text-zinc-500">Peak (vs 100n):</span>
                <span className="font-semibold text-amber-300">
                  {calc.peakEv}
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Paper White:</span>
                <span>{calc.sdrEv}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-zinc-500">Dynamic Range:</span>
                <span>{calc.drStops}</span>
              </div>
            </div>
            <div className="mt-2 text-[10px] text-zinc-500">
              {t("gaming.evStopsHint")}
            </div>
          </div>
        </div>
      </section>

      {/* Formulário de Cadastro de Jogo */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="flex items-center gap-2 border-b border-zinc-800/80 pb-3">
          <Gamepad2 className="h-4 w-4 text-cyan-400" />
          <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
            {t("gaming.addTitle")}
          </h3>
        </div>

        <form
          onSubmit={(e) => void handleSaveGame(e)}
          className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-12"
        >
          <div className="md:col-span-3">
            <label className="mb-1 block text-[11px] text-zinc-400">
              {t("gaming.gameName")}
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Cyberpunk 2077"
              className="w-full rounded-lg border border-zinc-800 bg-[#090c12] px-3 py-2 text-xs text-zinc-100 outline-none focus:border-cyan-500/50"
            />
          </div>

          <div className="md:col-span-4">
            <label className="mb-1 block text-[11px] text-zinc-400">
              {t("gaming.exeName")}
            </label>
            <div className="flex gap-1.5">
              <input
                type="text"
                value={exeName}
                onChange={(e) => setExeName(e.target.value)}
                placeholder="Cyberpunk2077.exe"
                className="font-mono-tech w-full rounded-lg border border-zinc-800 bg-[#090c12] px-3 py-2 text-xs text-zinc-100 outline-none focus:border-cyan-500/50"
              />
              <button
                type="button"
                onClick={() => void handleBrowseExe()}
                className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-xs text-zinc-200 hover:bg-zinc-800"
                title={t("gaming.browseExe")}
              >
                <FolderOpen className="h-3.5 w-3.5 text-cyan-400" />
              </button>
            </div>
          </div>

          <div className="md:col-span-3">
            <div className="mb-1 flex items-center justify-between text-[11px] text-zinc-400">
              <span>{t("gaming.pickRunning")}</span>
              <button
                type="button"
                onClick={() => void loadProcesses()}
                className="text-cyan-400 hover:text-cyan-300"
                title={t("gaming.refreshProcs")}
              >
                <RefreshCw
                  className={`h-3 w-3 ${loadingProcs ? "animate-spin" : ""}`}
                />
              </button>
            </div>
            <select
              value=""
              onChange={(e) => {
                const chosen = e.target.value;
                if (chosen) {
                  setExeName(chosen);
                  if (!name.trim()) setName(chosen.replace(/\.exe$/i, ""));
                }
              }}
              className="w-full rounded-lg border border-zinc-800 bg-[#090c12] px-2.5 py-2 text-xs text-zinc-200 outline-none focus:border-cyan-500/50"
            >
              <option value="">— {processes.length} .exe —</option>
              {processes.map((p) => (
                <option key={`${p.exe_name}-${p.pid}`} value={p.exe_name}>
                  {p.exe_name} (PID {p.pid})
                </option>
              ))}
            </select>
          </div>

          <div className="md:col-span-2">
            <label className="mb-1 block text-[11px] text-zinc-400">
              {t("gaming.presetLabel")}
            </label>
            <select
              value={presetId}
              onChange={(e) => setPresetId(e.target.value)}
              className="w-full rounded-lg border border-zinc-800 bg-[#090c12] px-2.5 py-2 text-xs text-zinc-200 outline-none focus:border-cyan-500/50"
            >
              <option value="">{t("gaming.presetNone")}</option>
              <option value="reference">{t("presets.quick.reference.name")}</option>
              <option value="competitive">{t("presets.quick.competitive.name")}</option>
              <option value="cinema">{t("presets.quick.cinema.name")}</option>
              {customPresets.map((cp) => (
                <option key={cp.id} value={cp.id}>
                  {cp.name}
                </option>
              ))}
            </select>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 pt-1 md:col-span-12">
            <div className="flex flex-wrap items-center gap-4 text-xs text-zinc-300">
              <label className="inline-flex cursor-pointer items-center gap-2">
                <input
                  type="checkbox"
                  checked={autoEnableHdr}
                  onChange={(e) => setAutoEnableHdr(e.target.checked)}
                  className="h-4 w-4 accent-cyan-400"
                />
                {t("gaming.autoHdr")}
              </label>
              <label className="inline-flex cursor-pointer items-center gap-2">
                <input
                  type="checkbox"
                  checked={revertHdrOnExit}
                  onChange={(e) => setRevertHdrOnExit(e.target.checked)}
                  className="h-4 w-4 accent-cyan-400"
                />
                {t("gaming.revertHdr")}
              </label>
            </div>

            <button
              type="submit"
              disabled={!exeName.trim()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-cyan-500 px-4 py-2 text-xs font-semibold text-zinc-950 transition hover:bg-cyan-400 disabled:opacity-45"
            >
              <Plus className="h-3.5 w-3.5" />
              {t("gaming.addGame")}
            </button>
          </div>
        </form>
      </section>

      {/* Lista de Jogos Cadastrados */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <h3 className="text-sm font-semibold uppercase tracking-wider text-zinc-200">
          {t("gaming.registeredTitle", { count: games.length })}
        </h3>

        {games.length === 0 ? (
          <p className="mt-3 text-xs text-zinc-500">{t("gaming.emptyGames")}</p>
        ) : (
          <div className="mt-3 space-y-2.5">
            {games.map((g) => (
              <div
                key={g.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-zinc-800/80 bg-[#090c12] px-4 py-3"
              >
                <div>
                  <div className="flex items-center gap-2">
                    <span className="text-sm font-semibold text-zinc-100">
                      {g.name}
                    </span>
                    <span className="font-mono-tech rounded bg-zinc-900 px-2 py-0.5 text-[11px] text-cyan-300">
                      {g.exe_name}
                    </span>
                    {g.preset_id && (
                      <span className="rounded border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[10px] text-amber-300">
                        Preset: {g.preset_id}
                      </span>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-3 text-xs text-zinc-400">
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={g.auto_enable_hdr}
                      onChange={(e) =>
                        void handleToggleGameField(g, {
                          auto_enable_hdr: e.target.checked,
                        })
                      }
                      className="accent-cyan-400"
                    />
                    {t("gaming.autoHdr")}
                  </label>
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={g.revert_hdr_on_exit}
                      onChange={(e) =>
                        void handleToggleGameField(g, {
                          revert_hdr_on_exit: e.target.checked,
                        })
                      }
                      className="accent-cyan-400"
                    />
                    {t("gaming.revertHdr")}
                  </label>
                  <button
                    type="button"
                    onClick={() => void handleDeleteGame(g.id)}
                    className="rounded border border-rose-500/30 bg-rose-500/10 p-1.5 text-rose-300 hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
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
