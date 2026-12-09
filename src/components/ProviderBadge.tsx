import React from "react";
import type { Agent, FallbackProviderView, LiveAgentStatus, MuseAccountView } from "../types";

interface ProviderBadgeProps {
  agent: Agent;
  account?: MuseAccountView;
  fallbacks: FallbackProviderView[];
  live?: LiveAgentStatus;
}

type ProviderBrand =
  | "muse"
  | "gemini"
  | "claude"
  | "openai"
  | "deepseek"
  | "openrouter"
  | "ollama"
  | "custom"
  | "unset";

function detectBrand(text: string): ProviderBrand {
  const s = text.toLowerCase();
  if (s.includes("gemini") || s.includes("google")) return "gemini";
  if (s.includes("claude") || s.includes("anthropic")) return "claude";
  if (s.includes("openai") || s.includes("gpt") || s.includes("chatgpt")) return "openai";
  if (s.includes("deepseek")) return "deepseek";
  if (s.includes("ollama") || s.includes("11434") || s.includes("llama")) return "ollama";
  if (s.includes("openrouter")) return "openrouter";
  return "custom";
}

function BrandLogo({ brand }: { brand: ProviderBrand }) {
  switch (brand) {
    case "muse":
      // Meta / Muse infinity loop icon
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <path
            d="M4.5 14.5C4.5 10.5 6.8 7.5 9.2 7.5C11.1 7.5 12.1 9.5 13 11.4C13.9 9.5 15.1 7.5 17 7.5C19.3 7.5 21 10.4 21 14C21 16.5 19.6 18 17.7 18C15.8 18 14.6 16.4 13.1 13.7C11.5 16.4 10.1 18 8.2 18C6 18 4.5 16.6 4.5 14.5Z"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "gemini":
      // 4-point Gemini sparkle star
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="currentColor">
          <path d="M12 2C12.8 7.2 16.8 11.2 22 12C16.8 12.8 12.8 16.8 12 22C11.2 16.8 7.2 12.8 2 12C7.2 11.2 11.2 7.2 12 2Z" />
        </svg>
      );
    case "claude":
      // Anthropic / Claude sunburst rays
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <path
            d="M12 3V8M12 16V21M3 12H8M16 12H21M5.6 5.6L9.1 9.1M14.9 14.9L18.4 18.4M18.4 5.6L14.9 9.1M9.1 14.9L5.6 18.4"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
          />
        </svg>
      );
    case "openai":
      // Geometric OpenAI-style hex blossom
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <circle cx="12" cy="12" r="3.2" stroke="currentColor" strokeWidth="1.9" />
          <path
            d="M12 3.5L19.4 7.8V16.2L12 20.5L4.6 16.2V7.8L12 3.5Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "deepseek":
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <path
            d="M3 14.5C5.5 11.5 9.5 10.5 13.5 11.5C16.8 12.3 19.2 10.5 21 8.5C20.5 13.8 17 18 11.5 18C7.5 18 4.8 16.6 3 14.5Z"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "openrouter":
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <circle cx="6" cy="12" r="2.2" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="18" cy="6.5" r="2.2" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="18" cy="17.5" r="2.2" stroke="currentColor" strokeWidth="1.8" />
          <path d="M8.2 11L15.8 7.5M8.2 13L15.8 16.5" stroke="currentColor" strokeWidth="1.8" />
        </svg>
      );
    case "ollama":
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <rect x="4" y="5" width="16" height="14" rx="4" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="9.5" cy="11.5" r="1.2" fill="currentColor" />
          <circle cx="14.5" cy="11.5" r="1.2" fill="currentColor" />
          <path d="M9.5 15H14.5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
        </svg>
      );
    case "custom":
      return (
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5 shrink-0" fill="none">
          <path d="M13 3L4 14H12L11 21L20 10H12L13 3Z" stroke="currentColor" strokeWidth="1.9" strokeLinejoin="round" />
        </svg>
      );
    default:
      return <span className="w-1.5 h-1.5 rounded-full bg-slate-500 shrink-0" />;
  }
}

const BRAND_STYLES: Record<ProviderBrand, { label: string; cls: string }> = {
  muse: {
    label: "Muse",
    cls: "bg-sky-500/15 text-sky-300 border-sky-400/35",
  },
  gemini: {
    label: "Gemini",
    cls: "bg-indigo-500/15 text-indigo-300 border-indigo-400/35",
  },
  claude: {
    label: "Claude",
    cls: "bg-amber-500/15 text-amber-300 border-amber-400/35",
  },
  openai: {
    label: "OpenAI",
    cls: "bg-emerald-500/15 text-emerald-300 border-emerald-400/35",
  },
  deepseek: {
    label: "DeepSeek",
    cls: "bg-blue-500/15 text-blue-300 border-blue-400/35",
  },
  openrouter: {
    label: "OpenRouter",
    cls: "bg-violet-500/15 text-violet-300 border-violet-400/35",
  },
  ollama: {
    label: "Ollama",
    cls: "bg-slate-200/10 text-slate-200 border-slate-400/35",
  },
  custom: {
    label: "API",
    cls: "bg-violet-500/15 text-violet-300 border-violet-400/35",
  },
  unset: {
    label: "Unset",
    cls: "bg-slate-800/80 text-slate-400 border-slate-700/70",
  },
};

export const ProviderBadge: React.FC<ProviderBadgeProps> = ({
  agent,
  account,
  fallbacks,
  live,
}) => {
  const assignedFallback =
    (agent.fallbackProviderId
      ? fallbacks.find((f) => f.id === agent.fallbackProviderId && f.enabled)
      : undefined) || fallbacks.find((f) => f.isDefault && f.enabled);

  let brand: ProviderBrand = "unset";
  let label = "Unset";

  if (live?.state === "fallback" && live.providerUsed) {
    const raw = live.providerUsed.replace(/^fallback:/i, "");
    brand = detectBrand(raw);
    label = brand === "custom" ? raw : BRAND_STYLES[brand].label;
  } else if (account?.hasCookie) {
    brand = "muse";
    label = "Muse";
  } else if (assignedFallback) {
    brand = detectBrand(`${assignedFallback.name} ${assignedFallback.model} ${assignedFallback.baseUrl}`);
    label = brand === "custom" ? assignedFallback.name : BRAND_STYLES[brand].label;
  }

  const style = BRAND_STYLES[brand];

  return (
    <span
      className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-md border text-[10px] font-semibold tracking-wide shrink-0 ${style.cls}`}
      title={`Sumber agent: ${label}`}
    >
      <BrandLogo brand={brand} />
      <span>{label}</span>
    </span>
  );
};
