import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Crown,
  PanelRightClose,
  PanelRightOpen,
  Plus,
  RefreshCw,
  RotateCcw,
} from "lucide-react";
import { AgentAvatar } from "./AgentAvatar";
import { ProviderBadge } from "./ProviderBadge";
import type {
  ActiveBurst,
  ActivePulse,
  Agent,
  AppSettings,
  FallbackProviderView,
  FireStrikeEvent,
  LiveAgentStatus,
  MuseAccountView,
  Room,
  SharedNote,
} from "../types";

interface WarRoomCanvasProps {
  agents: Agent[];
  accounts: MuseAccountView[];
  fallbacks: FallbackProviderView[];
  notes: SharedNote[];
  activeRoom?: Room;
  settings: AppSettings;
  liveStates: Record<string, LiveAgentStatus>;
  pulses: ActivePulse[];
  bursts: ActiveBurst[];
  fireStrike?: FireStrikeEvent | null;
  activeTargetIds?: string[];
  ownerBubble?: string;
  isRunning: boolean;
  drawerOpen: boolean;
  onOpenDrawer: () => void;
  onCloseDrawer: () => void;
  onSelectAgent: (agent: Agent) => void;
  onMentionAgent: (agent: Agent) => void;
  onQuickAddAgent: () => void;
  onRefreshQuotas: () => Promise<void>;
}

interface NodeBox {
  x: number;
  y: number;
  topY: number;
  bottomY: number;
}

function cleanBubbleText(text: string): string {
  return text
    .replace(/\*\*/g, "")
    .replace(/__/g, "")
    .replace(/`/g, "")
    .replace(/^#+\s*/gm, "")
    .replace(/\s+/g, " ")
    .trim();
}

function getNodeBoxInStage(el: HTMLElement, stage: HTMLElement): NodeBox {
  let left = 0;
  let top = 0;
  let cur: HTMLElement | null = el;
  while (cur && cur !== stage) {
    left += cur.offsetLeft;
    top += cur.offsetTop;
    cur = cur.offsetParent as HTMLElement | null;
  }
  const w = el.offsetWidth;
  const h = el.offsetHeight;
  return {
    x: left + w / 2,
    y: top + h / 2,
    topY: top,
    bottomY: top + h,
  };
}

const DIVISION_COLORS: Record<string, string> = {
  Command: "#a78bfa",
  Strategy: "#38bdf8",
  Engineering: "#34d399",
  Creative: "#f472b6",
  Review: "#fb923c",
  Research: "#818cf8",
  Operations: "#facc15",
};

const DIVISION_NEON_STOPS: Record<string, [string, string, string]> = {
  Command: ["#c084fc", "#38bdf8", "#f472b6"],
  Strategy: ["#22d3ee", "#38bdf8", "#818cf8"],
  Engineering: ["#34d399", "#00ffa3", "#22d3ee"],
  Creative: ["#f472b6", "#ff2e97", "#c084fc"],
  Review: ["#fbbf24", "#fb923c", "#f43f5e"],
  Research: ["#818cf8", "#38bdf8", "#c084fc"],
  Operations: ["#fde047", "#fb923c", "#f43f5e"],
};

const FALLBACK_NEON_CYCLE: [string, string, string][] = [
  ["#22d3ee", "#38bdf8", "#818cf8"],
  ["#34d399", "#00ffa3", "#22d3ee"],
  ["#f472b6", "#ff2e97", "#c084fc"],
  ["#fbbf24", "#fb923c", "#f43f5e"],
];

const getDivisionColor = (division: string, fallbackColor?: string) =>
  DIVISION_COLORS[division] || fallbackColor || "#38bdf8";

const getDivisionNeonStops = (
  division: string,
  idx: number,
  fallbackColor?: string
): [string, string, string] => {
  if (DIVISION_NEON_STOPS[division]) return DIVISION_NEON_STOPS[division];
  if (fallbackColor) return [fallbackColor, "#38bdf8", "#f472b6"];
  return FALLBACK_NEON_CYCLE[idx % FALLBACK_NEON_CYCLE.length];
};

function getAccountUsedPercent(acc?: MuseAccountView): number | null {
  if (!acc) return null;
  if (typeof acc.quotaDetail?.planUsedPercent === "number") {
    return acc.quotaDetail.planUsedPercent;
  }
  if (typeof acc.quotaPercent === "number") {
    return Math.max(0, Math.min(100, 100 - acc.quotaPercent));
  }
  return null;
}

const QuotaBar: React.FC<{ acc?: MuseAccountView }> = ({ acc }) => {
  const usedPct = getAccountUsedPercent(acc);
  const isWarning = usedPct !== null && usedPct >= 80;
  const isCritical = usedPct !== null && usedPct >= 90;
  const barColor =
    usedPct === null
      ? "#334155"
      : isCritical
      ? "#f43f5e"
      : isWarning
      ? "#f59e0b"
      : "#2563eb";

  return (
    <div className="mt-2">
      <div className="flex items-center gap-2">
        <div className="flex-1 h-1.5 rounded-full bg-slate-800/95 overflow-hidden">
          <div
            className="h-full rounded-full transition-all duration-300"
            style={{
              width: usedPct !== null ? `${Math.max(usedPct > 0 ? 4 : 0, usedPct)}%` : "0%",
              backgroundColor: barColor,
            }}
          />
        </div>
        <span
          className={`text-[10px] font-mono tabular-nums shrink-0 flex items-center gap-1 justify-end min-w-[34px] ${
            isCritical
              ? "text-rose-400 font-bold"
              : isWarning
              ? "text-amber-300 font-bold"
              : "text-slate-300"
          }`}
          title={
            isWarning
              ? `Peringatan: kuota Free plan sudah mencapai ${usedPct}%!`
              : usedPct !== null
              ? `Free plan: ${usedPct}% terpakai`
              : "Kuota belum tersinkron"
          }
        >
          {isWarning && <AlertTriangle className="w-3 h-3 shrink-0" />}
          {usedPct !== null ? `${usedPct}%` : "—%"}
        </span>
      </div>
    </div>
  );
};

export const WarRoomCanvas: React.FC<WarRoomCanvasProps> = ({
  agents,
  accounts,
  fallbacks,
  notes,
  activeRoom,
  settings,
  liveStates,
  pulses,
  bursts,
  fireStrike,
  activeTargetIds = [],
  ownerBubble,
  isRunning,
  drawerOpen,
  onOpenDrawer,
  onCloseDrawer,
  onSelectAgent,
  onMentionAgent,
  onQuickAddAgent,
  onRefreshQuotas,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const nodeRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const userZoomedRef = useRef(false);
  const [coords, setCoords] = useState<Record<string, NodeBox>>({});
  const [stageSize, setStageSize] = useState({ w: 1320, h: 960 });
  const [zoom, setZoom] = useState(0.78);
  const [refreshing, setRefreshing] = useState(false);

  const accountMap = useMemo(() => {
    const m = new Map<string, MuseAccountView>();
    accounts.forEach((a) => m.set(a.id, a));
    return m;
  }, [accounts]);

  const commander = useMemo(() => {
    return (
      agents.find((a) => a.isCommander) ||
      agents[0]
    );
  }, [agents]);

  const divisions = useMemo(() => {
    const map = new Map<string, Agent[]>();
    for (const a of agents) {
      if (commander && a.id === commander.id) continue;
      const div = a.division?.trim() || "Squad";
      const list = map.get(div) || [];
      list.push(a);
      map.set(div, list);
    }
    return Array.from(map.entries());
  }, [agents, commander]);

  // Uniform card width sized to fit the longest agent name on 1 clean line
  const uniformCardWidth = useMemo(() => {
    const longestName = agents.reduce((max, a) => Math.max(max, a.name.trim().length), 14);
    return Math.round(Math.max(276, Math.min(400, 148 + longestName * 8.6)));
  }, [agents]);

  const setNodeRef = (id: string) => (el: HTMLDivElement | null) => {
    if (el) nodeRefs.current.set(id, el);
    else nodeRefs.current.delete(id);
  };

  const recomputeCoords = (applyAutoFit = false) => {
    const stage = stageRef.current;
    if (!stage) return;
    const next: Record<string, NodeBox> = {};
    nodeRefs.current.forEach((el, id) => {
      next[id] = getNodeBoxInStage(el, stage);
    });
    const natW = Math.max(stage.offsetWidth, stage.scrollWidth, 960);
    const natH = Math.max(stage.offsetHeight, stage.scrollHeight, 680);
    setCoords(next);
    setStageSize((prev) =>
      prev.w === natW && prev.h === natH ? prev : { w: natW, h: natH }
    );

    if (applyAutoFit && !userZoomedRef.current && containerRef.current) {
      const cw = containerRef.current.clientWidth;
      const ch = containerRef.current.clientHeight;
      if (cw > 200 && ch > 200) {
        const fitW = (cw - 24) / natW;
        const fitH = (ch - 18) / natH;
        const ideal = +Math.max(0.55, Math.min(0.95, Math.min(fitW, fitH))).toFixed(3);
        setZoom((prev) => (Math.abs(prev - ideal) < 0.005 ? prev : ideal));
      }
    }
  };

  useLayoutEffect(() => {
    recomputeCoords(true);
    const raf = requestAnimationFrame(() => recomputeCoords(true));
    return () => cancelAnimationFrame(raf);
  }, [agents, divisions.length, activeRoom?.id, drawerOpen, uniformCardWidth]);

  useEffect(() => {
    const onResize = () => recomputeCoords(true);
    window.addEventListener("resize", onResize);

    // Observe both container & stage so SVG curves & auto-fit stay exact whenever layout changes
    const ro = new ResizeObserver(() => {
      requestAnimationFrame(() => recomputeCoords(true));
    });
    if (containerRef.current) ro.observe(containerRef.current);
    if (stageRef.current) ro.observe(stageRef.current);

    const t = setTimeout(() => recomputeCoords(true), 120);
    return () => {
      window.removeEventListener("resize", onResize);
      ro.disconnect();
      clearTimeout(t);
    };
  }, [agents, drawerOpen]);

  // Trackpad pinch-to-zoom (macOS ctrl+wheel & Safari/WKWebView gesture events)
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        userZoomedRef.current = true;
        const factor = Math.exp(-e.deltaY * 0.0045);
        setZoom((z) => Math.max(0.5, Math.min(1.4, +(z * factor).toFixed(3))));
      }
    };

    let gestureBaseZoom = 1;
    const onGestureStart = (e: Event) => {
      e.preventDefault();
      userZoomedRef.current = true;
      setZoom((current) => {
        gestureBaseZoom = current;
        return current;
      });
    };
    const onGestureChange = (e: Event) => {
      e.preventDefault();
      const scale = (e as unknown as { scale?: number }).scale ?? 1;
      setZoom(Math.max(0.5, Math.min(1.4, +(gestureBaseZoom * scale).toFixed(3))));
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("gesturestart", onGestureStart, { passive: false });
    el.addEventListener("gesturechange", onGestureChange, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("gesturestart", onGestureStart);
      el.removeEventListener("gesturechange", onGestureChange);
    };
  }, []);

  const handleResetView = () => {
    userZoomedRef.current = false;
    recomputeCoords(true);
    containerRef.current?.scrollTo({ top: 0, left: 0, behavior: "smooth" });
  };

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefreshQuotas();
      recomputeCoords(false);
    } finally {
      setRefreshing(false);
    }
  };

  const makeEdgeCurve = (from?: NodeBox, to?: NodeBox): string | null => {
    if (!from || !to) return null;
    const goingDown = from.y <= to.y;
    const y1 = goingDown ? from.bottomY : from.topY;
    const y2 = goingDown ? to.topY : to.bottomY;
    const midY = (y1 + y2) / 2;
    return `M ${from.x} ${y1} C ${from.x} ${midY}, ${to.x} ${midY}, ${to.x} ${y2}`;
  };

  // Derive active strike & multi-color neon illumination states (0% work when idle)
  const isStrikeActive = Boolean(fireStrike);
  const isOwnerLaunching = fireStrike?.phase === "launch";
  const isCommanderImpacted =
    fireStrike?.phase === "impact" || fireStrike?.phase === "cascade";
  const isCascadeActive = fireStrike?.phase === "cascade";

  const illuminatedTargetSet = useMemo(() => {
    const s = new Set<string>();
    if (isCascadeActive && fireStrike) {
      fireStrike.targetIds.forEach((id) => s.add(id));
    }
    if (isRunning) {
      activeTargetIds.forEach((id) => s.add(id));
    }
    return s;
  }, [isCascadeActive, fireStrike, isRunning, activeTargetIds]);

  const isAgentIlluminated = (agent: Agent): boolean => {
    if (!agent.enabled) return false;
    const st = liveStates[agent.id]?.state;
    if (st === "thinking" || st === "speaking" || st === "fallback") return true;
    return illuminatedTargetSet.has(agent.id);
  };

  return (
    <div className="relative flex-1 h-full overflow-hidden warroom-grid">
      {/* Pinned Top-Right Controls (stay locked while scrolling!) */}
      <div className="absolute top-3 right-3 z-30 flex items-center gap-1.5">
        <button
          onClick={handleResetView}
          className="px-2.5 py-1.5 rounded-xl glass-panel hover:bg-slate-800/90 text-slate-200 hover:text-cyan-200 text-[11px] font-semibold flex items-center gap-1.5 cursor-pointer transition"
          title="Reset Posisi Awal (100%)"
        >
          <RotateCcw className="w-3.5 h-3.5" />
          <span>Reset</span>
        </button>
        <button
          onClick={handleRefresh}
          disabled={refreshing}
          className="px-2.5 py-1.5 rounded-xl glass-panel hover:bg-slate-800/90 text-slate-200 hover:text-cyan-200 text-[11px] font-semibold flex items-center gap-1.5 cursor-pointer transition disabled:opacity-50"
          title="Refresh Kuota & Layout"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${refreshing ? "animate-spin text-cyan-400" : ""}`} />
          <span>Refresh</span>
        </button>
        {!drawerOpen ? (
          <button
            onClick={onOpenDrawer}
            className="px-3 py-1.5 rounded-xl glass-panel border-cyan-500/40 hover:bg-cyan-500/20 text-cyan-200 text-[11px] font-bold flex items-center gap-1.5 cursor-pointer transition shadow-[0_0_14px_rgba(34,211,238,0.18)]"
            title="Buka Discussion Drawer"
          >
            <PanelRightOpen className="w-3.5 h-3.5" />
            <span>Open Discussion</span>
          </button>
        ) : (
          <button
            onClick={onCloseDrawer}
            className="px-3 py-1.5 rounded-xl glass-panel border-rose-400/45 bg-rose-500/15 hover:bg-rose-500/28 text-rose-200 hover:text-white text-[11px] font-bold flex items-center gap-1.5 cursor-pointer transition shadow-[0_0_14px_rgba(244,63,94,0.18)]"
            title="Tutup Discussion Drawer"
          >
            <PanelRightClose className="w-3.5 h-3.5" />
            <span>Close Discussion</span>
          </button>
        )}
      </div>

      {/* Scrollable War Room Viewport with Centered Auto-Fit Wrapper */}
      <div ref={containerRef} className="w-full h-full overflow-auto">
        <div
          className="mx-auto flex justify-center items-start"
          style={{
            minWidth: "100%",
            minHeight: "100%",
            width: `${Math.ceil(stageSize.w * zoom)}px`,
            height: `${Math.ceil(stageSize.h * zoom)}px`,
          }}
        >
          <div
            className="relative shrink-0"
            style={{
              width: `${Math.ceil(stageSize.w * zoom)}px`,
              height: `${Math.ceil(stageSize.h * zoom)}px`,
            }}
          >
            {/* Unscaled Stage (exact offsetLeft/offsetTop coords, no CSS scale-transition lag) */}
            <div
              ref={stageRef}
              className="relative w-max px-12 pt-24 pb-28 origin-top-left"
              style={{ transform: `scale(${zoom})` }}
            >
        {/* SVG Connection & Live Pulse Layer */}
        <svg
          width={stageSize.w}
          height={stageSize.h}
          className="pointer-events-none absolute inset-0 z-0 overflow-visible"
        >
          <defs>
            <filter id="neonGlow" x="-40%" y="-40%" width="180%" height="180%">
              <feGaussianBlur stdDeviation="3.2" result="blur" />
              <feMerge>
                <feMergeNode in="blur" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
            <filter id="vividNeonGlow" x="-60%" y="-60%" width="220%" height="220%">
              <feGaussianBlur stdDeviation="5.5" result="blurOuter" />
              <feGaussianBlur stdDeviation="2.2" result="blurInner" />
              <feMerge>
                <feMergeNode in="blurOuter" />
                <feMergeNode in="blurInner" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>

            {/* Dynamic userSpaceOnUse multi-color gradients (only rendered when active!) */}
            {(isStrikeActive || isRunning) && commander && coords["owner"] && coords[commander.id] && (
              <linearGradient
                id="grad-owner-cmd"
                gradientUnits="userSpaceOnUse"
                x1={coords["owner"].x}
                y1={coords["owner"].bottomY}
                x2={coords[commander.id].x}
                y2={coords[commander.id].topY}
              >
                <stop offset="0%" stopColor="#fde047" />
                <stop offset="35%" stopColor="#fb923c" />
                <stop offset="70%" stopColor="#ff2e97" />
                <stop offset="100%" stopColor="#22d3ee" />
              </linearGradient>
            )}

            {(isCascadeActive || isRunning) &&
              commander &&
              coords[commander.id] &&
              divisions.map(([divName, members], divIdx) => {
                const divId = `div:${divName}`;
                const divPt = coords[divId];
                if (!divPt) return null;
                const [c1, c2, c3] = getDivisionNeonStops(divName, divIdx, members[0]?.color);
                return (
                  <React.Fragment key={`grads-${divId}`}>
                    <linearGradient
                      id={`grad-cmd-div-${divIdx}`}
                      gradientUnits="userSpaceOnUse"
                      x1={coords[commander.id].x}
                      y1={coords[commander.id].bottomY}
                      x2={divPt.x}
                      y2={divPt.topY}
                    >
                      <stop offset="0%" stopColor="#c084fc" />
                      <stop offset="48%" stopColor={c1} />
                      <stop offset="100%" stopColor={c2} />
                    </linearGradient>
                    {members.map((m) => {
                      const mPt = coords[m.id];
                      if (!mPt) return null;
                      return (
                        <linearGradient
                          key={`grad-m-${m.id}`}
                          id={`grad-div-agent-${m.id}`}
                          gradientUnits="userSpaceOnUse"
                          x1={divPt.x}
                          y1={divPt.bottomY}
                          x2={mPt.x}
                          y2={mPt.topY}
                        >
                          <stop offset="0%" stopColor={c2} />
                          <stop offset="52%" stopColor={m.color || c1} />
                          <stop offset="100%" stopColor={c3} />
                        </linearGradient>
                      );
                    })}
                  </React.Fragment>
                );
              })}
          </defs>

          {/* Owner -> Commander Connection & Attack Beam */}
          {commander && (() => {
            const d = makeEdgeCurve(coords["owner"], coords[commander.id]);
            if (!d) return null;
            const beamHot = isStrikeActive || isRunning;
            return (
              <g>
                {beamHot ? (
                  <>
                    {/* Outer blazing neon aura */}
                    <path
                      d={d}
                      fill="none"
                      stroke="url(#grad-owner-cmd)"
                      strokeWidth={isStrikeActive ? 10 : 7}
                      strokeOpacity={isStrikeActive ? 0.52 : 0.35}
                      strokeLinecap="round"
                      filter="url(#vividNeonGlow)"
                    />
                    {/* Prismatic multi-color core */}
                    <path
                      d={d}
                      fill="none"
                      stroke="url(#grad-owner-cmd)"
                      strokeWidth={isStrikeActive ? 4 : 2.8}
                      strokeLinecap="round"
                    />
                    {/* Rapid electric white energy dashes */}
                    <path
                      d={d}
                      fill="none"
                      stroke="#ffffff"
                      strokeWidth={1.7}
                      strokeOpacity={0.9}
                      className="flow-line-vivid"
                    />
                    {/* Blazing projectile attack comet on Fire click */}
                    {fireStrike && (
                      <g key={`attack-beam-${fireStrike.id}`}>
                        <circle r="13" fill="#fb923c" fillOpacity="0.45" filter="url(#vividNeonGlow)">
                          <animateMotion dur="0.28s" repeatCount="1" path={d} fill="freeze" />
                          <animate attributeName="opacity" values="1;1;0" keyTimes="0;0.82;1" dur="0.34s" fill="freeze" />
                        </circle>
                        <circle r="6.5" fill="#ffffff" filter="url(#vividNeonGlow)">
                          <animateMotion dur="0.28s" repeatCount="1" path={d} fill="freeze" />
                          <animate attributeName="opacity" values="1;1;0" keyTimes="0;0.82;1" dur="0.34s" fill="freeze" />
                        </circle>
                        <circle r="4.5" fill="#22d3ee" filter="url(#neonGlow)">
                          <animateMotion begin="0.06s" dur="0.28s" repeatCount="1" path={d} fill="freeze" />
                          <animate attributeName="opacity" values="0;1;0" keyTimes="0;0.4;1" begin="0.06s" dur="0.32s" fill="freeze" />
                        </circle>
                      </g>
                    )}
                  </>
                ) : (
                  <path
                    d={d}
                    fill="none"
                    stroke="rgba(56, 189, 248, 0.32)"
                    strokeWidth={1.5}
                  />
                )}
              </g>
            );
          })()}

          {/* Commander -> Division Hubs -> Agents (Vivid Multi-Color Neon when lit) */}
          {commander &&
            divisions.map(([divName, members], divIdx) => {
              const divId = `div:${divName}`;
              const [c1, c2] = getDivisionNeonStops(divName, divIdx, members[0]?.color);
              const cmdToDiv = makeEdgeCurve(coords[commander.id], coords[divId]);
              const anyLit = members.some((m) => isAgentIlluminated(m));
              return (
                <g key={divId}>
                  {cmdToDiv &&
                    (anyLit ? (
                      <>
                        <path
                          d={cmdToDiv}
                          fill="none"
                          stroke={`url(#grad-cmd-div-${divIdx})`}
                          strokeWidth={8}
                          strokeOpacity={0.38}
                          strokeLinecap="round"
                          filter="url(#vividNeonGlow)"
                        />
                        <path
                          d={cmdToDiv}
                          fill="none"
                          stroke={`url(#grad-cmd-div-${divIdx})`}
                          strokeWidth={3}
                          strokeLinecap="round"
                        />
                        <path
                          d={cmdToDiv}
                          fill="none"
                          stroke="#ffffff"
                          strokeWidth={1.3}
                          strokeOpacity={0.78}
                          className="flow-line-vivid"
                        />
                        {isCascadeActive && fireStrike && (
                          <g key={`div-comet-${fireStrike.id}-${divIdx}`}>
                            <circle r="8" fill={c1} fillOpacity="0.55" filter="url(#vividNeonGlow)">
                              <animateMotion
                                begin={`${(divIdx * 0.05).toFixed(2)}s`}
                                dur="0.46s"
                                repeatCount="1"
                                path={cmdToDiv}
                                fill="freeze"
                              />
                              <animate
                                attributeName="opacity"
                                values="0;1;1;0"
                                keyTimes="0;0.1;0.85;1"
                                begin={`${(divIdx * 0.05).toFixed(2)}s`}
                                dur="0.5s"
                                fill="freeze"
                              />
                            </circle>
                            <circle r="3.8" fill="#ffffff">
                              <animateMotion
                                begin={`${(divIdx * 0.05).toFixed(2)}s`}
                                dur="0.46s"
                                repeatCount="1"
                                path={cmdToDiv}
                                fill="freeze"
                              />
                              <animate
                                attributeName="opacity"
                                values="0;1;1;0"
                                keyTimes="0;0.1;0.85;1"
                                begin={`${(divIdx * 0.05).toFixed(2)}s`}
                                dur="0.5s"
                                fill="freeze"
                              />
                            </circle>
                          </g>
                        )}
                      </>
                    ) : (
                      <path
                        d={cmdToDiv}
                        fill="none"
                        stroke="rgba(148, 163, 184, 0.22)"
                        strokeWidth={1.3}
                      />
                    ))}
                  {members.map((m, mIdx) => {
                    const divToAgent = makeEdgeCurve(coords[divId], coords[m.id]);
                    if (!divToAgent) return null;
                    const active = isAgentIlluminated(m);
                    return active ? (
                      <g key={`edge-${m.id}`}>
                        <path
                          d={divToAgent}
                          fill="none"
                          stroke={`url(#grad-div-agent-${m.id})`}
                          strokeWidth={7}
                          strokeOpacity={0.36}
                          strokeLinecap="round"
                          filter="url(#vividNeonGlow)"
                        />
                        <path
                          d={divToAgent}
                          fill="none"
                          stroke={`url(#grad-div-agent-${m.id})`}
                          strokeWidth={2.7}
                          strokeLinecap="round"
                        />
                        <path
                          d={divToAgent}
                          fill="none"
                          stroke="#ffffff"
                          strokeWidth={1.2}
                          strokeOpacity={0.75}
                          className="flow-line-vivid"
                        />
                        {isCascadeActive && fireStrike && (
                          <g key={`agent-comet-${fireStrike.id}-${m.id}`}>
                            <circle r="7" fill={m.color || c2} fillOpacity="0.6" filter="url(#vividNeonGlow)">
                              <animateMotion
                                begin={`${(0.28 + divIdx * 0.05 + mIdx * 0.08).toFixed(2)}s`}
                                dur="0.48s"
                                repeatCount="1"
                                path={divToAgent}
                                fill="freeze"
                              />
                              <animate
                                attributeName="opacity"
                                values="0;1;1;0"
                                keyTimes="0;0.1;0.85;1"
                                begin={`${(0.28 + divIdx * 0.05 + mIdx * 0.08).toFixed(2)}s`}
                                dur="0.52s"
                                fill="freeze"
                              />
                            </circle>
                            <circle r="3.4" fill="#ffffff">
                              <animateMotion
                                begin={`${(0.28 + divIdx * 0.05 + mIdx * 0.08).toFixed(2)}s`}
                                dur="0.48s"
                                repeatCount="1"
                                path={divToAgent}
                                fill="freeze"
                              />
                              <animate
                                attributeName="opacity"
                                values="0;1;1;0"
                                keyTimes="0;0.1;0.85;1"
                                begin={`${(0.28 + divIdx * 0.05 + mIdx * 0.08).toFixed(2)}s`}
                                dur="0.52s"
                                fill="freeze"
                              />
                            </circle>
                          </g>
                        )}
                      </g>
                    ) : (
                      <path
                        key={`edge-${m.id}`}
                        d={divToAgent}
                        fill="none"
                        stroke="rgba(148, 163, 184, 0.16)"
                        strokeWidth={1.1}
                      />
                    );
                  })}
                </g>
              );
            })}

          {/* Animated Signal Packets */}
          {pulses.map((p) => {
            const from = coords[p.fromId];
            const to = coords[p.toId];
            const pathD = makeEdgeCurve(from, to);
            if (!pathD) return null;
            return (
              <g key={p.id}>
                <path
                  d={pathD}
                  fill="none"
                  stroke={p.color}
                  strokeWidth="3.2"
                  strokeOpacity="0.82"
                  filter="url(#vividNeonGlow)"
                />
                <circle r="6" fill={p.color} filter="url(#vividNeonGlow)">
                  <animateMotion dur="0.95s" repeatCount="1" path={pathD} fill="freeze" />
                </circle>
                <circle r="2.8" fill="#ffffff">
                  <animateMotion dur="0.95s" repeatCount="1" path={pathD} fill="freeze" />
                </circle>
              </g>
            );
          })}
        </svg>

        {/* Commander Direct Attack Impact Burst VFX (anime starburst + twin shockwaves + callout) */}
        {isCommanderImpacted && fireStrike && commander && coords[commander.id] && (
          <div
            key={`cmd-impact-${fireStrike.id}`}
            className="pointer-events-none absolute z-30"
            style={{ left: coords[commander.id].x, top: coords[commander.id].y }}
          >
            {/* Primary hot flame-orange shockwave */}
            <div
              className="impact-ring-primary absolute w-36 h-36 rounded-full border-[3px]"
              style={{
                borderColor: "#fb923c",
                boxShadow:
                  "0 0 36px rgba(251, 146, 60, 0.9), inset 0 0 24px rgba(244, 63, 94, 0.55)",
              }}
            />
            {/* Secondary electric cyan-violet shockwave */}
            <div
              className="impact-ring-secondary absolute w-36 h-36 rounded-full border-2"
              style={{
                borderColor: "#22d3ee",
                boxShadow:
                  "0 0 34px rgba(34, 211, 238, 0.85), inset 0 0 20px rgba(168, 85, 247, 0.5)",
              }}
            />
            {/* Crisp anime starburst spikes */}
            <svg
              width="190"
              height="190"
              viewBox="-95 -95 190 190"
              className="impact-starburst absolute overflow-visible"
            >
              {[0, 45, 90, 135, 180, 225, 270, 315].map((deg, i) => {
                const spikeColor =
                  i % 3 === 0 ? "#fde047" : i % 3 === 1 ? "#ff2e97" : "#22d3ee";
                return (
                  <polygon
                    key={deg}
                    points="0,-88 6,-34 0,-42 -6,-34"
                    fill={spikeColor}
                    transform={`rotate(${deg})`}
                  />
                );
              })}
            </svg>
            {/* Manga-style impact callout badge */}
            <div className="impact-callout absolute -top-16 left-0 whitespace-nowrap px-3.5 py-1 rounded-full text-[11px] font-black tracking-wider uppercase text-slate-950 bg-gradient-to-r from-amber-300 via-orange-400 to-rose-400 border border-white/80 shadow-[0_0_26px_rgba(251,146,60,0.9)]">
              ⚡ ドン! COMMAND HIT
            </div>
          </div>
        )}

        {/* Radar Broadcast Shockwave Bursts */}
        {bursts.map((b) => {
          const pt = coords[b.sourceId] || coords["owner"];
          if (!pt) return null;
          return (
            <div
              key={b.id}
              className="pointer-events-none absolute z-20"
              style={{ left: pt.x, top: pt.y }}
            >
              <div
                className="shockwave-ring w-32 h-32 rounded-full border-2"
                style={{
                  borderColor: b.color,
                  boxShadow: `0 0 32px ${b.color}66, inset 0 0 24px ${b.color}44`,
                }}
              />
              <div
                className="speech-bubble absolute -top-12 left-1/2 -translate-x-1/2 whitespace-nowrap px-3 py-1 rounded-full text-xs font-black tracking-wider uppercase text-slate-950 shadow-xl"
                style={{ backgroundColor: b.color }}
              >
                {b.label}
              </div>
            </div>
          );
        })}

        {/* TOP ROW: Centered Owner / Boss Node */}
        <div className="relative z-10 flex items-center justify-center mb-16">
          <div
            ref={setNodeRef("owner")}
            className={`relative node-card rounded-2xl px-4 py-3 flex items-center gap-3.5 min-w-[270px] border-sky-500/40 shadow-[0_0_28px_rgba(56,189,248,0.16)] ${
              isOwnerLaunching ? "owner-launch-flash" : ""
            }`}
          >
            <div className="w-11 h-11 rounded-full bg-gradient-to-br from-cyan-400 to-indigo-500 p-0.5 shrink-0 overflow-hidden">
              <AgentAvatar
                name={settings.ownerName}
                image={settings.ownerAvatarImage}
                color="#38bdf8"
                sizeClass="w-full h-full"
                textClass="text-sm"
                className="bg-slate-950"
              />
            </div>
            <div className="min-w-0">
              <div className="text-[10px] font-bold uppercase tracking-widest text-sky-400">
                {settings.teamName || "Muse Team"} • {settings.ownerTitle}
              </div>
              <div className="text-sm font-black text-white whitespace-nowrap">
                {settings.ownerName}
              </div>
              <div className="text-[10px] text-slate-400 truncate">
                Channel: <span className="text-cyan-300">#{activeRoom?.name || "agen-umum"}</span>
              </div>
            </div>

            {ownerBubble && (
              <div className="speech-bubble absolute bottom-full mb-3.5 left-1/2 -translate-x-1/2 w-max max-w-[460px] bg-white text-slate-950 text-[11.5px] font-bold px-3.5 py-2 rounded-2xl shadow-[0_12px_30px_rgba(0,0,0,0.65)] border-2 border-cyan-300 z-30">
                <div className="flex items-start gap-2">
                  <span className="px-1.5 py-0.5 rounded-md bg-cyan-500 text-slate-950 text-[9px] font-black uppercase tracking-wider shrink-0 mt-0.5">
                    Command
                  </span>
                  <span className="line-clamp-2 whitespace-normal leading-snug">
                    {ownerBubble}
                  </span>
                </div>
                <span className="absolute top-full left-1/2 -translate-x-1/2 -mt-px w-0 h-0 border-x-[7px] border-x-transparent border-t-[7px] border-t-white" />
              </div>
            )}
          </div>
        </div>

        {/* TIER 2: Commander / Lead Orchestrator Node */}
        {commander && (
          <div className="relative z-10 flex justify-center mb-16">
            {(() => {
              const live = liveStates[commander.id];
              const acc = commander.museAccountId
                ? accountMap.get(commander.museAccountId)
                : undefined;
              const isThinking = live?.state === "thinking";
              const isSpeaking = live?.state === "speaking";
              const isFb = live?.state === "fallback";
              const cmdLevel = Math.max(1, Math.floor(commander.messageCount / 5) + 1);
              return (
                <div
                  ref={setNodeRef(commander.id)}
                  onClick={() => onSelectAgent(commander)}
                  className={`relative node-card cursor-pointer rounded-2xl px-5 py-3.5 min-w-[330px] max-w-[400px] ${
                    isCommanderImpacted
                      ? "commander-hit-impact"
                      : isThinking
                      ? "node-thinking"
                      : ""
                  }`}
                  style={{
                    borderColor: isCommanderImpacted
                      ? "#fb923c"
                      : isSpeaking || isThinking
                      ? commander.color
                      : isFb
                      ? "#a78bfa"
                      : "rgba(167, 139, 250, 0.45)",
                    boxShadow: isCommanderImpacted
                      ? "0 0 0 2px rgba(251,146,60,0.85), 0 0 38px rgba(244,63,94,0.55), 0 0 60px rgba(34,211,238,0.35)"
                      : isSpeaking
                      ? `0 0 28px ${commander.color}55`
                      : `0 0 20px rgba(167, 139, 250, 0.16)`,
                  }}
                >
                  {live?.bubble && (
                    <div className="speech-bubble absolute bottom-full mb-2.5 left-1/2 -translate-x-1/2 max-w-[300px] bg-white text-slate-950 text-[11px] font-bold px-3 py-1.5 rounded-2xl shadow-2xl border border-cyan-300 truncate z-30">
                      {cleanBubbleText(live.bubble)}
                    </div>
                  )}

                  <div className="flex items-start justify-between gap-3">
                    <div className="flex items-center gap-3 min-w-0">
                      <div
                        className="w-12 h-12 rounded-full overflow-hidden shrink-0 border-2 shadow-lg"
                        style={{
                          borderColor: commander.color,
                          boxShadow: `0 0 14px ${commander.color}55`,
                        }}
                      >
                        <AgentAvatar
                          name={commander.name}
                          image={commander.avatarImage}
                          color={commander.color}
                          sizeClass="w-full h-full"
                          textClass="text-sm"
                        />
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <Crown className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                          <span className="text-sm font-black text-white whitespace-nowrap">
                            {commander.name}
                          </span>
                        </div>
                        <div className="text-[11px] text-slate-400 flex items-center gap-1.5 mt-0.5">
                          <span>{commander.role}</span>
                          <span className="text-[9.5px] font-mono px-1.5 py-0.2 rounded bg-violet-500/15 text-violet-300 border border-violet-500/30">
                            {commander.codename}
                          </span>
                        </div>
                      </div>
                    </div>

                    <span
                      className="text-[10.5px] font-mono font-bold px-1.5 py-0.5 rounded-md bg-slate-900/90 border border-slate-700/80 shrink-0"
                      style={{ color: commander.color }}
                      title={`Aktivitas: ${commander.messageCount} respons`}
                    >
                      Lv.{cmdLevel}
                    </span>
                  </div>

                  {/* Token Quota Bar & Percentage (Gambar 5 style) */}
                  <QuotaBar acc={acc} />

                  {/* Provider Source Strip */}
                  <div className="flex items-center justify-between gap-2 mt-2 pt-2 border-t border-slate-800/80 text-[10px]">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span
                        className={`w-2 h-2 rounded-full shrink-0 ${
                          acc?.authStatus === "authenticated"
                            ? "bg-emerald-400"
                            : acc?.hasCookie
                            ? "bg-amber-400"
                            : "bg-slate-600"
                        }`}
                      />
                      <span className="text-slate-300 truncate max-w-[160px]">
                        {acc?.label || commander.name}
                      </span>
                    </div>
                    <ProviderBadge
                      agent={commander}
                      account={acc}
                      fallbacks={fallbacks}
                      live={live}
                    />
                  </div>
                </div>
              );
            })()}
          </div>
        )}

        {/* TIER 3: Dynamic Division Columns & Uniform 1-Line Agent Cards */}
        <div
          className="relative z-10 flex flex-nowrap justify-center gap-10 items-start"
        >
          {divisions.map(([divName, members]) => {
            const divId = `div:${divName}`;
            const divColor = getDivisionColor(divName, members[0]?.color);
            const activeCount = members.filter((m) => m.enabled).length;
            const divLit = members.some((m) => isAgentIlluminated(m));

            return (
              <div
                key={divId}
                className="flex flex-col items-center gap-10 shrink-0"
                style={{ width: `${uniformCardWidth}px` }}
              >
                <div
                  ref={setNodeRef(divId)}
                  className="px-4 py-1.5 rounded-xl glass-panel flex items-center gap-2 border shadow-lg transition-all duration-200"
                  style={{
                    borderColor: divLit ? divColor : `${divColor}55`,
                    boxShadow: divLit
                      ? `0 0 24px ${divColor}99, inset 0 0 12px ${divColor}33`
                      : `0 0 18px ${divColor}22`,
                  }}
                >
                  <span
                    className="w-2 h-2 rounded-full"
                    style={{ backgroundColor: divColor }}
                  />
                  <span className="text-xs font-bold tracking-wide text-slate-100">
                    {divName}
                  </span>
                  <span className="text-[10px] font-mono text-slate-400">
                    {activeCount}/{members.length}
                  </span>
                </div>

                <div className="w-full grid grid-cols-1 gap-10">
                  {members.map((agent) => {
                    const live = liveStates[agent.id];
                    const acc = agent.museAccountId
                      ? accountMap.get(agent.museAccountId)
                      : undefined;
                    const isThinking = live?.state === "thinking";
                    const isSpeaking = live?.state === "speaking";
                    const isFb = live?.state === "fallback";
                    const isErr = live?.state === "error";
                    const isLit = isAgentIlluminated(agent);
                    const agentLevel = Math.max(1, Math.floor(agent.messageCount / 4) + 1);

                    return (
                      <div
                        key={agent.id}
                        ref={setNodeRef(agent.id)}
                        onClick={() => onSelectAgent(agent)}
                        className={`relative node-card cursor-pointer rounded-xl p-3.5 w-full ${
                          !agent.enabled ? "opacity-45 grayscale" : ""
                        } ${
                          isCascadeActive && isLit
                            ? "agent-cascade-ignite"
                            : isThinking
                            ? "node-thinking"
                            : ""
                        }`}
                        style={{
                          borderColor: isErr
                            ? "#fb7185"
                            : isFb
                            ? "#a78bfa"
                            : isSpeaking || isThinking || isLit
                            ? agent.color
                            : undefined,
                          boxShadow: isLit
                            ? `0 0 26px ${agent.color}77, inset 0 0 14px ${agent.color}22`
                            : isSpeaking
                            ? `0 0 22px ${agent.color}4d`
                            : isFb
                            ? "0 0 20px rgba(167,139,250,0.35)"
                            : undefined,
                        }}
                      >
                        {live?.bubble && (
                          <div className="speech-bubble absolute bottom-full mb-2 left-1/2 -translate-x-1/2 max-w-[250px] bg-white text-slate-950 text-[10.5px] font-bold px-2.5 py-1 rounded-xl shadow-xl border border-slate-200 truncate z-30">
                            {cleanBubbleText(live.bubble)}
                          </div>
                        )}

                        {/* Clean Header: Full Name + Top-Right Level Badge */}
                        <div className="flex items-start justify-between gap-2">
                          <div className="flex items-center gap-2.5 min-w-0 flex-1">
                            <div
                              className="relative w-10 h-10 rounded-full shrink-0 border-2"
                              style={{ borderColor: `${agent.color}cc` }}
                            >
                              <AgentAvatar
                                name={agent.name}
                                image={agent.avatarImage}
                                color={agent.color}
                                sizeClass="w-full h-full"
                                textClass="text-xs"
                              />
                              <span
                                className={`absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full border-2 border-[#0a0f1d] ${
                                  isThinking
                                    ? "bg-cyan-400 animate-ping"
                                    : isSpeaking
                                    ? "bg-emerald-400"
                                    : isFb
                                    ? "bg-violet-400"
                                    : isErr
                                    ? "bg-rose-500"
                                    : acc?.authStatus === "authenticated"
                                    ? "bg-emerald-500"
                                    : "bg-slate-600"
                                }`}
                              />
                            </div>

                            <div className="min-w-0 flex-1">
                              <div className="text-[13px] font-bold text-slate-100 leading-tight whitespace-nowrap">
                                {agent.name}
                              </div>
                              <div className="text-[10.5px] text-slate-400 whitespace-nowrap truncate mt-0.5">
                                {agent.role}
                              </div>
                            </div>
                          </div>

                          <span
                            className="text-[10px] font-mono font-bold px-1.5 py-0.5 rounded-md bg-slate-900/90 border border-slate-800 shrink-0"
                            style={{ color: agent.color }}
                            title={`Aktivitas: ${agent.messageCount} respons`}
                          >
                            Lv.{agentLevel}
                          </span>
                        </div>

                        {/* Token Quota Bar & Percentage (always shown cleanly on every agent) */}
                        <QuotaBar acc={acc} />

                        {/* Compact Footer: Codename + Provider Source Badge */}
                        <div className="mt-2 pt-1.5 border-t border-slate-800/70 flex items-center justify-between gap-2 text-[10px]">
                          <span className="text-slate-500 font-mono text-[9.5px]">
                            {agent.codename}
                          </span>
                          <ProviderBadge
                            agent={agent}
                            account={acc}
                            fallbacks={fallbacks}
                            live={live}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      </div>
      </div>
      </div>
      </div>

      {/* Permanently Pinned Bottom-Left Full-Squad Dock (never scrolls away, smart edge-aligned hover popups!) */}
      <div className="absolute bottom-4 left-4 z-30 flex items-center gap-2 max-w-[calc(100%-2rem)] flex-wrap pointer-events-auto">
        {agents.map((a, idx) => {
          const live = liveStates[a.id];
          const activeAnim =
            live?.state === "speaking" || live?.state === "thinking";
          const tooltipAlign =
            idx <= 2
              ? "left-0"
              : idx >= agents.length - 2 && agents.length >= 6
              ? "right-0"
              : "left-1/2 -translate-x-1/2";
          return (
            <div key={a.id} className="relative group">
              <div
                className={`pointer-events-none opacity-0 group-hover:opacity-100 translate-y-1.5 group-hover:translate-y-0 transition-all duration-150 absolute bottom-full ${tooltipAlign} mb-2.5 z-50 whitespace-nowrap`}
              >
                <div
                  className="px-2.5 py-1.5 rounded-xl bg-[#0c1428] border shadow-[0_10px_28px_rgba(0,0,0,0.75)] flex items-center gap-1.5"
                  style={{ borderColor: `${a.color}88` }}
                >
                  <span
                    className="w-2 h-2 rounded-full shrink-0"
                    style={{ backgroundColor: a.color }}
                  />
                  <span className="text-[11px] font-bold text-white">{a.name}</span>
                  <span className="text-[10px] text-slate-400">• {a.role}</span>
                </div>
              </div>

              <button
                onClick={() => onMentionAgent(a)}
                className={`relative w-11 h-11 rounded-2xl overflow-hidden border-2 shadow-lg transition-transform duration-150 hover:-translate-y-1 hover:scale-110 cursor-pointer ${
                  activeAnim ? "float-bob" : ""
                } ${!a.enabled ? "opacity-45 grayscale" : ""}`}
                style={{
                  borderColor: a.color,
                  background: `radial-gradient(circle at 30% 30%, ${a.color}55, #090e1c)`,
                }}
              >
                <AgentAvatar
                  name={a.name}
                  image={a.avatarImage}
                  color={a.color}
                  sizeClass="w-full h-full"
                  roundedClass="rounded-none"
                  textClass="text-xs"
                />
                {live?.state === "speaking" && (
                  <span className="absolute top-0.5 right-0.5 w-2.5 h-2.5 rounded-full bg-emerald-400 border-2 border-slate-950" />
                )}
              </button>
            </div>
          );
        })}

        <div className="relative group">
          <div
            className={`pointer-events-none opacity-0 group-hover:opacity-100 translate-y-1.5 group-hover:translate-y-0 transition-all duration-150 absolute bottom-full ${
              agents.length >= 5 ? "right-0" : "left-0"
            } mb-2.5 z-50 whitespace-nowrap`}
          >
            <div className="px-2.5 py-1 rounded-xl bg-[#0c1428] border border-cyan-400/50 text-[11px] font-bold text-cyan-200 shadow-xl">
              Tambah Agent Baru
            </div>
          </div>
          <button
            onClick={onQuickAddAgent}
            className="h-11 px-3.5 rounded-2xl bg-cyan-500/20 hover:bg-cyan-500/30 border-2 border-dashed border-cyan-400/55 text-cyan-200 text-xs font-bold flex items-center gap-1.5 shadow-lg cursor-pointer transition-transform duration-150 hover:-translate-y-0.5 hover:scale-105"
          >
            <Plus className="w-4 h-4" />
            <span>Add</span>
          </button>
        </div>
      </div>
    </div>
  );
};
