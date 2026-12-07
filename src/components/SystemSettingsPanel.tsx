import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Bell,
  Power,
  RefreshCw,
  Settings,
  Shield,
  ShieldCheck,
} from "lucide-react";
import { api } from "../api";
import type { DriverGuardEvent, SystemSettingsView } from "../types";

interface Props {
  settings: SystemSettingsView;
  guardLog: Array<DriverGuardEvent & { timestamp: string }>;
  onSettingsChange: (next: SystemSettingsView) => void;
  onReapplyNow: () => Promise<void>;
  onNotify: (type: "success" | "error", text: string) => void;
}

export const SystemSettingsPanel: React.FC<Props> = ({
  settings,
  guardLog,
  onSettingsChange,
  onReapplyNow,
  onNotify,
}) => {
  const { t } = useTranslation();
  const [saving, setSaving] = useState(false);
  const [reapplying, setReapplying] = useState(false);

  const toggleSetting = async (patch: Partial<SystemSettingsView>) => {
    const next = { ...settings, ...patch };
    setSaving(true);
    try {
      const saved = await api.updateSystemSettings(next);
      onSettingsChange(saved);
      onNotify("success", t("toasts.settingsSaved"));
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-5">
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3.5">
          <div>
            <h3 className="flex items-center gap-2 text-sm font-semibold uppercase tracking-wider text-zinc-200">
              <Settings className="h-4 w-4 text-cyan-400" />
              {t("system.title")}
            </h3>
            <p className="mt-1 text-xs text-zinc-400">{t("system.subtitle")}</p>
          </div>

          <button
            type="button"
            disabled={reapplying}
            onClick={async () => {
              setReapplying(true);
              try {
                await onReapplyNow();
              } finally {
                setReapplying(false);
              }
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-3.5 py-2 text-xs font-semibold text-cyan-200 hover:bg-cyan-500/25 disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${reapplying ? "animate-spin" : ""}`}
            />
            {t("system.reapplyNow")}
          </button>
        </div>

        <div className="mt-4 space-y-3">
          {/* Minimize to Tray */}
          <label className="flex cursor-pointer items-start justify-between gap-4 rounded-lg border border-zinc-800/80 bg-[#090c12] p-4">
            <div className="flex items-start gap-3">
              <Bell className="mt-0.5 h-4 w-4 shrink-0 text-cyan-400" />
              <div>
                <div className="text-sm font-semibold text-zinc-100">
                  {t("system.trayToggleTitle")}
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  {t("system.trayToggleDesc")}
                </p>
              </div>
            </div>
            <input
              type="checkbox"
              disabled={saving}
              checked={settings.minimize_to_tray}
              onChange={(e) =>
                void toggleSetting({ minimize_to_tray: e.target.checked })
              }
              className="mt-1 h-4 w-4 shrink-0 accent-cyan-400"
            />
          </label>

          {/* Driver Guard */}
          <label className="flex cursor-pointer items-start justify-between gap-4 rounded-lg border border-zinc-800/80 bg-[#090c12] p-4">
            <div className="flex items-start gap-3">
              <Shield className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
              <div>
                <div className="text-sm font-semibold text-zinc-100">
                  {t("system.guardToggleTitle")}
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  {t("system.guardToggleDesc")}
                </p>
              </div>
            </div>
            <input
              type="checkbox"
              disabled={saving}
              checked={settings.driver_guard_enabled}
              onChange={(e) =>
                void toggleSetting({ driver_guard_enabled: e.target.checked })
              }
              className="mt-1 h-4 w-4 shrink-0 accent-cyan-400"
            />
          </label>

          {/* Autostart */}
          <label className="flex cursor-pointer items-start justify-between gap-4 rounded-lg border border-zinc-800/80 bg-[#090c12] p-4">
            <div className="flex items-start gap-3">
              <Power className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
              <div>
                <div className="text-sm font-semibold text-zinc-100">
                  {t("system.autostartToggleTitle")}
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  {t("system.autostartToggleDesc")}
                </p>
              </div>
            </div>
            <input
              type="checkbox"
              disabled={saving}
              checked={settings.autostart_enabled}
              onChange={(e) =>
                void toggleSetting({ autostart_enabled: e.target.checked })
              }
              className="mt-1 h-4 w-4 shrink-0 accent-cyan-400"
            />
          </label>
        </div>

        {/* Info Bandeja */}
        <div className="mt-4 rounded-lg border border-zinc-800/70 bg-[#090c12]/80 px-4 py-3 text-xs text-zinc-400">
          <div className="font-semibold text-zinc-200">
            {t("system.trayMenuTitle")}
          </div>
          <p className="mt-1">{t("system.trayMenuItems")}</p>
        </div>
      </section>

      {/* Log do Driver Guard */}
      <section className="rounded-xl border border-zinc-800/90 bg-[#0e1118]/95 p-5 shadow-xl shadow-black/30">
        <h3 className="flex items-center gap-2 text-sm font-semibold uppercase tracking-wider text-zinc-200">
          <ShieldCheck className="h-4 w-4 text-emerald-400" />
          {t("system.guardLogTitle")}
        </h3>

        {guardLog.length === 0 ? (
          <p className="mt-3 text-xs text-zinc-500">
            {t("system.guardLogEmpty")}
          </p>
        ) : (
          <div className="mt-3 space-y-2">
            {guardLog.map((ev, idx) => (
              <div
                key={`${ev.timestamp}-${idx}`}
                className="flex items-center justify-between rounded-lg border border-emerald-500/25 bg-emerald-500/5 px-3.5 py-2 text-xs text-emerald-200"
              >
                <span>
                  {t("toasts.driverGuardRestored", { name: ev.profile_name })} (
                  {ev.device_name})
                </span>
                <span className="font-mono-tech text-[10px] text-emerald-400/80">
                  {ev.timestamp}
                </span>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
