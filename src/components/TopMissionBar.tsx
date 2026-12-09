import React, { useEffect, useMemo, useState } from "react";
import {
  Activity,
  Gauge,
  Settings,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import type { Agent, AppSettings, MuseAccountView } from "../types";

interface TopMissionBarProps {
  agents: Agent[];
  accounts: MuseAccountView[];
  settings: AppSettings;
  onOpenSettings: () => void;
  isRunning: boolean;
  currentRound: number;
  maxRounds: number;
  pulseEnergy: number;
}

function getUsedPercent(acc: MuseAccountView): number | null {
  if (typeof acc.quotaDetail?.planUsedPercent === "number") {
    return acc.quotaDetail.planUsedPercent;
  }
  if (typeof acc.quotaPercent === "number") {
    return Math.max(0, Math.min(100, 100 - acc.quotaPercent));
  }
  return null;
}

// Isolated clock component so the rest of TopMissionBar renders 0 times/sec when idle!
const LiveClock: React.FC = () => {
  const [clock, setClock] = useState(() =>
    new Date().toLocaleTimeString("en-GB", { hour12: false })
  );
  useEffect(() => {
    const id = setInterval(() => {
      if (!document.hidden) {
        setClock(new Date().toLocaleTimeString("en-GB", { hour12: false }));
      }
    }, 1000);
    return () => clearInterval(id);
  }, []);
  return (
    <span className="font-mono text-sm font-bold text-slate-100 tracking-wider tabular-nums">
      {clock}
    </span>
  );
};

// Pure CSS-animated ECG wave (zero JS timers, zero React re-renders!)
const IDLE_ECG_PATH =
  "M0,12 L32,12 L38,10 L42,14 L46,6 L50,17 L54,11 L60,12 L120,12 L152,12 L158,10 L162,14 L166,6 L170,17 L174,11 L180,12 L240,12";
const ACTIVE_ECG_PATH =
  "M0,12 L28,12 L35,8 L40,16 L45,2 L50,21 L55,9 L62,12 L120,12 L148,12 L155,8 L160,16 L165,2 L170,21 L175,9 L182,12 L240,12";

export const TopMissionBar: React.FC<TopMissionBarProps> = React.memo(({
  accounts,
  settings,
  onOpenSettings,
  isRunning,
  currentRound,
  maxRounds,
}) => {
  const healthyAccounts = accounts.filter((a) => a.authStatus === "authenticated").length;

  const avgTokenUse = useMemo(() => {
    const vals = accounts
      .map(getUsedPercent)
      .filter((v): v is number => v !== null);
    if (vals.length === 0) return null;
    return Math.round(vals.reduce((a, b) => a + b, 0) / vals.length);
  }, [accounts]);

  return (
    <header className="h-12 shrink-0 border-b border-slate-800/80 bg-[#060a14] px-3.5 flex items-center justify-between gap-3 select-none z-30">
      {/* Left: LIVE + Clock + Team Name + Telemetry */}
      <div className="flex items-center gap-3.5 min-w-0">
        <div className="flex items-center gap-2">
          <span className="relative flex h-2.5 w-2.5">
            {isRunning && (
              <span className="animate-ping absolute inline-flex h-full w-full rounded-full opacity-75 bg-rose-500" />
            )}
            <span
              className={`relative inline-flex rounded-full h-2.5 w-2.5 ${
                isRunning ? "bg-rose-500" : "bg-emerald-400"
              }`}
            />
          </span>
          <span className="text-[11px] font-black tracking-[0.18em] text-rose-400">
            LIVE
          </span>
          <LiveClock />
        </div>

        <div className="px-2.5 py-0.5 rounded-md bg-violet-500/15 border border-violet-400/35 text-[11px] font-black tracking-wider uppercase text-violet-200 truncate max-w-[170px]">
          {settings.teamName || "Agents Hub"}
        </div>

        <div className="hidden md:flex items-center gap-4 text-[11px] ml-1">
          <div className="flex items-center gap-1.5">
            <ShieldCheck className="w-3.5 h-3.5 text-emerald-400" />
            <span className="text-slate-400">Agent Ready</span>
            <span className="font-mono font-bold text-emerald-300">
              {healthyAccounts}/{accounts.length}
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            <Gauge className="w-3.5 h-3.5 text-sky-400" />
            <span className="text-slate-400">Avg Token Use</span>
            <span
              className={`font-mono font-bold ${
                avgTokenUse !== null && avgTokenUse >= 80
                  ? "text-amber-300"
                  : "text-sky-300"
              }`}
            >
              {avgTokenUse !== null ? `${avgTokenUse}%` : "—"}
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            <Activity className="w-3.5 h-3.5 text-amber-400" />
            <span className="text-slate-400">Round</span>
            <span className="font-mono font-bold text-amber-300">
              {isRunning ? `${currentRound}/${maxRounds}` : "IDLE"}
            </span>
          </div>

          <div
            className="hidden xl:flex items-center gap-1.5 ml-1"
            title="Live Activity Pulse: indikator denyut sinyal aktivitas agen"
          >
            <span className="text-[10px] font-mono uppercase tracking-widest text-cyan-400/80">
              PULSE
            </span>
            <div className="w-[115px] h-6 overflow-hidden">
              <svg
                width="240"
                height="24"
                viewBox="0 0 240 24"
                className={`ecg-track ${isRunning ? "ecg-track-active" : ""}`}
              >
                <defs>
                  <linearGradient id="topEcgGrad" x1="0" y1="0" x2="1" y2="0">
                    <stop offset="0%" stopColor="#22d3ee" stopOpacity="0.35" />
                    <stop offset="50%" stopColor="#22d3ee" stopOpacity="1" />
                    <stop offset="100%" stopColor="#34d399" stopOpacity="0.45" />
                  </linearGradient>
                </defs>
                <path
                  d={isRunning ? ACTIVE_ECG_PATH : IDLE_ECG_PATH}
                  fill="none"
                  stroke="url(#topEcgGrad)"
                  strokeWidth="1.7"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            </div>
          </div>
        </div>

        {settings.sandboxMode && (
          <span className="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-amber-500/15 text-amber-300 border border-amber-500/35 flex items-center gap-1">
            <Sparkles className="w-3 h-3" /> Sandbox Demo
          </span>
        )}
      </div>

      {/* Far Right: Single Clean Setting Button */}
      <div className="flex items-center shrink-0">
        <button
          onClick={onOpenSettings}
          className="px-3 py-1.5 rounded-lg text-xs font-semibold bg-slate-900 hover:bg-slate-800 text-slate-100 border border-slate-700/80 hover:border-cyan-500/40 flex items-center gap-1.5 transition cursor-pointer"
          title="Buka Pengaturan Agents & War Room"
        >
          <Settings className="w-3.5 h-3.5 text-cyan-400" />
          <span>Setting</span>
        </button>
      </div>
    </header>
  );
});
