import React from "react";
import { Radio } from "lucide-react";
import type { TickerItem } from "../types";

interface BottomTickerProps {
  items: TickerItem[];
}

const kindStyle = (kind: string) => {
  switch (kind) {
    case "dispatch":
      return "text-cyan-300";
    case "reply":
      return "text-emerald-300";
    case "handoff":
      return "text-violet-300";
    case "fallback":
      return "text-amber-300";
    case "error":
      return "text-rose-400";
    default:
      return "text-slate-300";
  }
};

export const BottomTicker: React.FC<BottomTickerProps> = ({ items }) => {
  const displayItems: TickerItem[] =
    items.length > 0
      ? items
      : [
          {
            id: "boot-1",
            timestamp: new Date().toLocaleTimeString("en-GB", { hour12: false }),
            text: "Agents Hub War Room Online — SQLite WAL Local DB & AES-256-GCM Keychain Ready",
            kind: "system",
          },
          {
            id: "boot-2",
            timestamp: new Date().toLocaleTimeString("en-GB", { hour12: false }),
            text: "Tip: Klik [Setting] di bar atas untuk mengatur Agents, Cookie Muse, Role/Divisi, & Fallback API",
            kind: "dispatch",
          },
        ];

  const doubled = [...displayItems, ...displayItems];

  return (
    <footer className="h-8 shrink-0 border-t border-slate-800/80 bg-[#04070f]/95 px-3 flex items-center gap-3 overflow-hidden select-none z-30">
      <div className="flex items-center gap-1.5 shrink-0 px-2 py-0.5 rounded bg-cyan-500/15 border border-cyan-500/30">
        <Radio className="w-3 h-3 text-cyan-400 animate-pulse" />
        <span className="text-[10px] font-bold tracking-wider uppercase text-cyan-300">
          LIVE FEED
        </span>
      </div>

      <div className="relative flex-1 overflow-hidden">
        <div className="ticker-track flex items-center gap-8">
          {doubled.map((item, idx) => (
            <div
              key={`${item.id}-${idx}`}
              className="flex items-center gap-2 text-[11px] whitespace-nowrap"
            >
              <span className="font-mono text-slate-500">{item.timestamp}</span>
              <span className={`font-medium ${kindStyle(item.kind)}`}>
                {item.text}
              </span>
              <span className="text-slate-700">•</span>
            </div>
          ))}
        </div>
      </div>

      <div className="hidden sm:block text-[10px] font-mono text-slate-500 shrink-0">
        AGENTS HUB • RUST NATIVE
      </div>
    </footer>
  );
};
