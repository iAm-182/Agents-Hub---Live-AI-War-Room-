import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Cpu,
  Crown,
  Database,
  GripVertical,
  ImagePlus,
  KeyRound,
  Plus,
  RefreshCw,
  Settings,
  ShieldAlert,
  Sparkles,
  Trash2,
  Users,
  X,
  Zap,
} from "lucide-react";
import type {
  Agent,
  AppSettings,
  FallbackProviderView,
  MuseAccountView,
} from "../types";
import { api } from "../api";
import { AgentAvatar, readImageFileAsDataUrl } from "./AgentAvatar";
import { CustomSelect } from "./CustomSelect";

interface FleetManagerModalProps {
  open: boolean;
  initialTab: "agents" | "settings";
  editingAgent?: Agent | null;
  agents: Agent[];
  accounts: MuseAccountView[];
  fallbacks: FallbackProviderView[];
  settings: AppSettings;
  dbPath: string;
  onClose: () => void;
  onRefresh: () => Promise<void>;
}

const COLORS = [
  "#22d3ee",
  "#38bdf8",
  "#818cf8",
  "#34d399",
  "#10b981",
  "#f472b6",
  "#fb7185",
  "#f97316",
  "#facc15",
  "#a78bfa",
];

const FALLBACK_PRESETS = [
  {
    label: "OpenAI (GPT-4o-mini)",
    kind: "openai_compatible",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
  },
  {
    label: "Gemini (Native API)",
    kind: "gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
    model: "gemini-2.5-flash",
  },
  {
    label: "Claude (via OpenRouter)",
    kind: "openai_compatible",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "anthropic/claude-sonnet-4",
  },
  {
    label: "OpenRouter",
    kind: "openai_compatible",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "google/gemini-2.5-flash",
  },
  {
    label: "DeepSeek",
    kind: "openai_compatible",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
  },
  {
    label: "Ollama (Local Mac)",
    kind: "openai_compatible",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "llama3.2",
  },
];

const INPUT_CLASS =
  "w-full h-9 px-3 rounded-xl bg-slate-950/95 border border-slate-700/80 focus:border-cyan-500/70 focus:outline-none text-xs text-white transition";
const LABEL_ROW_CLASS = "h-5 mb-1.5 flex items-center justify-between gap-2";
const LABEL_TEXT_CLASS = "text-[10px] font-bold uppercase tracking-wider text-slate-400";

export const FleetManagerModal: React.FC<FleetManagerModalProps> = ({
  open,
  initialTab,
  editingAgent,
  agents,
  accounts,
  fallbacks,
  settings,
  dbPath,
  onClose,
  onRefresh,
}) => {
  const [tab, setTab] = useState<"agents" | "settings">(initialTab);
  const [toast, setToast] = useState<string | null>(null);

  // Unified Agent + Muse Account form
  const [agentForm, setAgentForm] = useState<Agent | null>(null);
  const [accLabel, setAccLabel] = useState("");
  const [accCookie, setAccCookie] = useState("");
  const [accProxy, setAccProxy] = useState("");
  const [testingAcc, setTestingAcc] = useState(false);

  // Pointer-based Drag & Drop reorder state (100% reliable in Tauri macOS WKWebView & Windows WebView2)
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [optimisticOrder, setOptimisticOrder] = useState<Agent[] | null>(null);
  const rosterItemRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const dragSessionRef = useRef<{
    id: string;
    startY: number;
    moved: boolean;
    initialOrder: Agent[];
    currentOrder: Agent[];
  } | null>(null);
  const suppressClickRef = useRef(false);

  // Delete confirmation modal state
  const [confirmDeleteAgent, setConfirmDeleteAgent] = useState<Agent | null>(null);

  // Inline Fallback API manager inside Agents tab
  const [showFallbackManager, setShowFallbackManager] = useState(false);
  const [fbId, setFbId] = useState<string | null>(null);
  const [fbName, setFbName] = useState("");
  const [fbKind, setFbKind] = useState("openai_compatible");
  const [fbBaseUrl, setFbBaseUrl] = useState("https://api.openai.com/v1");
  const [fbModel, setFbModel] = useState("gpt-4o-mini");
  const [fbApiKey, setFbApiKey] = useState("");
  const [fbDefault, setFbDefault] = useState(true);

  // Settings draft + Role/Division add inputs
  const [settingsDraft, setSettingsDraft] = useState<AppSettings>(settings);
  const [newRoleInput, setNewRoleInput] = useState("");
  const [newDivInput, setNewDivInput] = useState("");

  const displayedAgents = optimisticOrder ?? agents;

  const accountMap = useMemo(() => {
    const m = new Map<string, MuseAccountView>();
    accounts.forEach((a) => m.set(a.id, a));
    return m;
  }, [accounts]);

  const roleOptions = useMemo(() => {
    const base = settings.availableRoles?.length
      ? settings.availableRoles
      : ["Moderator & Commander", "Chief Strategist", "Lead Engineer", "Product Designer"];
    const merged =
      agentForm?.role && !base.includes(agentForm.role)
        ? [agentForm.role, ...base]
        : base;
    return merged.map((r) => ({ value: r, label: r }));
  }, [settings.availableRoles, agentForm?.role]);

  const divisionOptions = useMemo(() => {
    const base = settings.availableDivisions?.length
      ? settings.availableDivisions
      : ["Command", "Strategy", "Engineering", "Creative", "Review"];
    const merged =
      agentForm?.division && !base.includes(agentForm.division)
        ? [agentForm.division, ...base]
        : base;
    return merged.map((d) => ({ value: d, label: d }));
  }, [settings.availableDivisions, agentForm?.division]);

  const fallbackOptions = useMemo(
    () => [
      { value: "", label: "Fallback Default Global" },
      ...fallbacks.map((fb) => ({
        value: fb.id,
        label: fb.name,
        sublabel: fb.model,
      })),
    ],
    [fallbacks]
  );

  const loadAgentIntoForm = (agent: Agent | null) => {
    setAgentForm(agent);
    if (!agent) {
      setAccLabel("");
      setAccCookie("");
      setAccProxy("");
      return;
    }
    const linked = agent.museAccountId ? accountMap.get(agent.museAccountId) : undefined;
    setAccLabel(linked?.label || agent.name);
    setAccCookie("");
    setAccProxy(linked?.proxyUrl || "");
  };

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab, open]);

  useEffect(() => {
    setSettingsDraft(settings);
  }, [settings]);

  useEffect(() => {
    setOptimisticOrder(null);
  }, [agents]);

  // Global pointermove / pointerup listeners for silky-smooth card dragging
  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const sess = dragSessionRef.current;
      if (!sess) return;
      if (!sess.moved && Math.abs(e.clientY - sess.startY) < 6) {
        return;
      }
      if (!sess.moved) {
        sess.moved = true;
        suppressClickRef.current = true;
        setDraggingId(sess.id);
      }

      const cur = sess.currentOrder;
      const curIdx = cur.findIndex((a) => a.id === sess.id);
      if (curIdx === -1) return;

      // Determine target index by comparing cursor Y with sibling card midpoints
      let targetIdx = curIdx;
      for (let i = 0; i < cur.length; i++) {
        const el = rosterItemRefs.current.get(cur[i].id);
        if (!el) continue;
        const rect = el.getBoundingClientRect();
        const midY = rect.top + rect.height / 2;
        if (i < curIdx && e.clientY < midY) {
          targetIdx = i;
          break;
        }
        if (i > curIdx && e.clientY > midY) {
          targetIdx = i;
        }
      }

      if (targetIdx !== curIdx) {
        const next = [...cur];
        const [movedItem] = next.splice(curIdx, 1);
        next.splice(targetIdx, 0, movedItem);
        const normalized = next.map((a, idx) => ({
          ...a,
          sortOrder: idx,
          isCommander: idx === 0,
        }));
        sess.currentOrder = normalized;
        setOptimisticOrder(normalized);
      }
    };

    const onPointerUp = async () => {
      const sess = dragSessionRef.current;
      if (!sess) return;
      dragSessionRef.current = null;
      setDraggingId(null);

      if (!sess.moved) return;

      // Keep click suppressed for this release tick
      setTimeout(() => {
        suppressClickRef.current = false;
      }, 60);

      const oldIds = sess.initialOrder.map((a) => a.id);
      const newIds = sess.currentOrder.map((a) => a.id);
      const changed = oldIds.some((id, idx) => id !== newIds[idx]);
      if (!changed) {
        setOptimisticOrder(null);
        return;
      }

      const leaderChanged = oldIds[0] !== newIds[0];
      const newLeader = sess.currentOrder[0];
      try {
        await api.reorderAgents(newIds);
        await onRefresh();
        if (leaderChanged && newLeader) {
          setToast(`👑 "${newLeader.name}" sekarang menjadi Commander!`);
          setTimeout(() => setToast(null), 3500);
        } else {
          setToast("Urutan agen diperbarui.");
          setTimeout(() => setToast(null), 2500);
        }
      } catch (err) {
        setOptimisticOrder(null);
        setToast(`Gagal mengubah urutan: ${String(err)}`);
        setTimeout(() => setToast(null), 3500);
      }
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
    };
  }, [onRefresh]);

  useEffect(() => {
    if (!open) return;
    if (editingAgent) {
      loadAgentIntoForm(editingAgent);
      setTab("agents");
    } else if (!agentForm && agents.length > 0) {
      loadAgentIntoForm(agents[0]);
    }
  }, [editingAgent, open]);

  if (!open) return null;

  const notify = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 4000);
  };

  const linkedAccount = agentForm?.museAccountId
    ? accountMap.get(agentForm.museAccountId)
    : undefined;

  const selectedRank = agentForm?.id
    ? displayedAgents.findIndex((a) => a.id === agentForm.id)
    : -1;

  const startNewAgent = () => {
    const nextNum = displayedAgents.length + 1;
    const defaultRole = roleOptions[0]?.value || "Specialist Agent";
    const defaultDiv =
      divisionOptions.find((d) => d.value !== "Command")?.value ||
      divisionOptions[0]?.value ||
      "Strategy";
    const fresh: Agent = {
      id: "",
      name: `Agent-${nextNum}`,
      codename: `SPIDER-${String(nextNum).padStart(2, "0")}`,
      role: defaultRole,
      division: defaultDiv,
      systemPrompt:
        "You are a specialist agent in the War Room. Contribute sharp insights from your assigned role.",
      color: COLORS[displayedAgents.length % COLORS.length],
      avatarEmoji: "",
      avatarImage: null,
      isCommander: displayedAgents.length === 0,
      enabled: true,
      sortOrder: nextNum,
      museAccountId: null,
      fallbackProviderId: null,
      messageCount: 0,
      createdAt: "",
    };
    loadAgentIntoForm(fresh);
  };

  const handleSaveAgentAndAccount = async () => {
    if (!agentForm || !agentForm.name.trim()) return;
    const savedAcc = await api.saveMuseAccount({
      id: agentForm.museAccountId || null,
      label: accLabel.trim() || agentForm.name.trim(),
      rawCookie: accCookie.trim() ? accCookie : agentForm.museAccountId ? null : "",
      proxyUrl: accProxy.trim() || null,
    });

    const isTop = agentForm.id
      ? displayedAgents[0]?.id === agentForm.id
      : displayedAgents.length === 0;

    const savedAgent = await api.saveAgent({
      ...agentForm,
      isCommander: isTop,
      museAccountId: savedAcc.id,
    });

    await onRefresh();
    setAgentForm(savedAgent);
    setAccLabel(savedAcc.label);
    setAccCookie("");
    setAccProxy(savedAcc.proxyUrl || "");
    notify(
      accCookie.trim()
        ? `Agent "${savedAgent.name}" & Cookie terenkripsi tersimpan!`
        : `Agent "${savedAgent.name}" tersimpan!`
    );
  };

  const handleTestCurrentAgentAccount = async () => {
    if (!agentForm) return;
    setTestingAcc(true);
    try {
      let targetAccId = agentForm.museAccountId || null;
      if (accCookie.trim() || !targetAccId) {
        const savedAcc = await api.saveMuseAccount({
          id: targetAccId,
          label: accLabel.trim() || agentForm.name.trim(),
          rawCookie: accCookie.trim() ? accCookie : targetAccId ? null : "",
          proxyUrl: accProxy.trim() || null,
        });
        targetAccId = savedAcc.id;
        if (agentForm.id) {
          await api.saveAgent({ ...agentForm, museAccountId: savedAcc.id });
        }
        setAgentForm((prev) => (prev ? { ...prev, museAccountId: savedAcc.id } : prev));
        setAccCookie("");
      }

      if (!targetAccId) {
        notify("Simpan agent dulu sebelum Test.");
        return;
      }
      const res = await api.testMuseAccount(targetAccId);
      await onRefresh();
      notify(`${res.account.label}: ${res.message}`);
    } catch (e) {
      notify(`Test error: ${String(e)}`);
    } finally {
      setTestingAcc(false);
    }
  };

  const executeDeleteAgent = async () => {
    if (!confirmDeleteAgent) return;
    const target = confirmDeleteAgent;
    setConfirmDeleteAgent(null);
    await api.deleteAgent(target.id);
    if (target.museAccountId) {
      await api.deleteMuseAccount(target.museAccountId).catch(() => {});
    }
    if (agentForm?.id === target.id) {
      loadAgentIntoForm(null);
    }
    await onRefresh();
    notify(`Agent "${target.name}" telah dihapus.`);
  };

  const startCardPointerDrag = (e: React.PointerEvent<HTMLDivElement>, agentId: string) => {
    // Only primary mouse button, ignore clicks on interactive buttons inside card
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest("button")) return;
    dragSessionRef.current = {
      id: agentId,
      startY: e.clientY,
      moved: false,
      initialOrder: [...displayedAgents],
      currentOrder: [...displayedAgents],
    };
  };

  const handleSaveFallback = async () => {
    if (!fbName.trim() || !fbModel.trim()) return;
    const saved = await api.saveFallbackProvider({
      id: fbId,
      name: fbName.trim(),
      kind: fbKind,
      baseUrl: fbBaseUrl.trim(),
      model: fbModel.trim(),
      apiKey: fbApiKey.trim() ? fbApiKey.trim() : fbId ? null : "",
      isDefault: fbDefault,
      enabled: true,
    });
    await onRefresh();
    notify(`Fallback provider "${saved.name}" tersimpan!`);
    setFbId(null);
    setFbName("");
    setFbApiKey("");
  };

  const handleAddRole = () => {
    const clean = newRoleInput.trim();
    if (!clean) return;
    const cur = settingsDraft.availableRoles || [];
    if (!cur.includes(clean)) {
      setSettingsDraft({
        ...settingsDraft,
        availableRoles: [...cur, clean],
      });
    }
    setNewRoleInput("");
  };

  const handleAddDivision = () => {
    const clean = newDivInput.trim();
    if (!clean) return;
    const cur = settingsDraft.availableDivisions || [];
    if (!cur.includes(clean)) {
      setSettingsDraft({
        ...settingsDraft,
        availableDivisions: [...cur, clean],
      });
    }
    setNewDivInput("");
  };

  const handleSaveSettings = async () => {
    await api.saveSettings(settingsDraft);
    await onRefresh();
    notify("Pengaturan Agents Hub tersimpan!");
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="relative w-full max-w-5xl h-[86vh] glass-panel rounded-2xl border border-slate-700/80 shadow-2xl flex flex-col overflow-hidden">
        {/* Modal Header — Title Left, [Agents | Settings] + Highlighted [X] Right */}
        <div className="px-5 py-3.5 border-b border-slate-800 flex items-center justify-between gap-4">
          <h2 className="text-sm font-black tracking-wide text-white uppercase flex items-center gap-2">
            <Cpu className="w-4 h-4 text-cyan-400" />
            Agents Hub Control
          </h2>

          <div className="flex items-center gap-3">
            <div className="flex items-center gap-1 bg-slate-950/90 p-1 rounded-xl border border-slate-800">
              {(
                [
                  ["agents", "Agents", Users],
                  ["settings", "Settings", Settings],
                ] as const
              ).map(([id, label, Icon]) => (
                <button
                  key={id}
                  onClick={() => setTab(id)}
                  className={`px-3.5 py-1.5 rounded-lg text-xs font-bold flex items-center gap-1.5 cursor-pointer transition ${
                    tab === id
                      ? "bg-cyan-500/20 text-cyan-200 border border-cyan-500/40"
                      : "text-slate-400 hover:text-slate-200"
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  {label}
                </button>
              ))}
            </div>

            <button
              onClick={onClose}
              title="Tutup"
              className="w-9 h-9 rounded-xl bg-rose-500/18 hover:bg-rose-500/35 border border-rose-400/50 text-rose-200 hover:text-white flex items-center justify-center shadow-[0_0_14px_rgba(244,63,94,0.22)] transition cursor-pointer"
            >
              <X className="w-4 h-4 stroke-[2.5]" />
            </button>
          </div>
        </div>

        {toast && (
          <div className="px-5 py-2 bg-emerald-500/15 border-b border-emerald-500/30 text-xs font-semibold text-emerald-200">
            {toast}
          </div>
        )}

        {/* Body */}
        <div className="flex-1 overflow-hidden flex">
          {/* TAB 1: UNIFIED AGENTS */}
          {tab === "agents" && (
            <div className="flex-1 grid grid-cols-12 overflow-hidden">
              {/* Left Roster with Fixed WKWebView Drag & Drop */}
              <div className="col-span-5 border-r border-slate-800 flex flex-col overflow-hidden">
                <div className="p-3 border-b border-slate-800 space-y-1.5">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-bold text-slate-300">
                      Roster ({displayedAgents.length} Agents)
                    </span>
                    <button
                      onClick={startNewAgent}
                      className="px-2.5 py-1 rounded-lg bg-emerald-500/20 hover:bg-emerald-500/30 border border-emerald-500/40 text-emerald-300 text-xs font-bold flex items-center gap-1 cursor-pointer"
                    >
                      <Plus className="w-3.5 h-3.5" /> Tambah Agent
                    </button>
                  </div>
                  <div className="text-[10px] text-slate-500 flex items-center gap-1">
                    <GripVertical className="w-3 h-3 text-slate-600" />
                    <span>
                      Tarik card naik/turun — posisi paling atas otomatis jadi{" "}
                      <strong className="text-amber-300">Commander</strong>.
                    </span>
                  </div>
                </div>

                <div className="flex-1 overflow-y-auto p-2.5 space-y-1.5">
                  {displayedAgents.map((a, idx) => {
                    const acc = a.museAccountId ? accountMap.get(a.museAccountId) : undefined;
                    const isTop = idx === 0;
                    const isBeingDragged = draggingId === a.id;
                    return (
                      <div
                        key={a.id}
                        ref={(el) => {
                          if (el) rosterItemRefs.current.set(a.id, el);
                          else rosterItemRefs.current.delete(a.id);
                        }}
                        onPointerDown={(e) => startCardPointerDrag(e, a.id)}
                        onClick={() => {
                          if (suppressClickRef.current) return;
                          loadAgentIntoForm(a);
                        }}
                        className={`p-2.5 rounded-xl border flex items-center justify-between gap-2 transition select-none touch-none ${
                          isBeingDragged
                            ? "border-cyan-400 bg-cyan-500/25 shadow-[0_0_24px_rgba(34,211,238,0.35)] scale-[1.02] cursor-grabbing z-20 relative"
                            : agentForm?.id === a.id
                            ? "bg-cyan-500/15 border-cyan-500/50 cursor-grab"
                            : "bg-slate-900/70 border-slate-800 hover:border-slate-700 cursor-grab"
                        }`}
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          <GripVertical className="w-3.5 h-3.5 text-slate-600 hover:text-slate-300 shrink-0 cursor-grab active:cursor-grabbing" />
                          <div
                            className="relative w-9 h-9 rounded-full overflow-hidden border shrink-0"
                            style={{ borderColor: a.color }}
                          >
                            <AgentAvatar
                              name={a.name}
                              image={a.avatarImage}
                              color={a.color}
                              sizeClass="w-full h-full"
                              textClass="text-xs"
                            />
                          </div>
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              {isTop && (
                                <Crown className="w-3 h-3 text-amber-400 shrink-0" />
                              )}
                              <span className="text-xs font-bold text-slate-100 truncate">
                                {a.name}
                              </span>
                            </div>
                            <div className="flex items-center gap-1.5 text-[10px] mt-0.5">
                              <span className="text-slate-400 truncate">{a.role}</span>
                              <span className="text-slate-600">•</span>
                              {acc?.authStatus === "authenticated" ? (
                                <span className="text-emerald-400 font-semibold shrink-0">
                                  Muse Ready
                                </span>
                              ) : acc?.hasCookie ? (
                                <span className="text-amber-400 shrink-0">
                                  {acc.authStatus}
                                </span>
                              ) : (
                                <span className="text-slate-500 shrink-0">No Cookie</span>
                              )}
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center gap-1 shrink-0">
                          <button
                            onClick={async (e) => {
                              e.stopPropagation();
                              await api.saveAgent({ ...a, enabled: !a.enabled });
                              await onRefresh();
                            }}
                            className={`px-2 py-0.5 rounded text-[10px] font-bold cursor-pointer ${
                              a.enabled
                                ? "bg-emerald-500/20 text-emerald-300"
                                : "bg-slate-800 text-slate-500"
                            }`}
                          >
                            {a.enabled ? "ON" : "OFF"}
                          </button>
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              setConfirmDeleteAgent(a);
                            }}
                            className="p-1 rounded hover:bg-slate-800 text-slate-500 hover:text-rose-400 cursor-pointer"
                            title={`Hapus ${a.name}`}
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Right Unified Editor — Uniform Aligned Boxes & Custom Dropdowns */}
              <div className="col-span-7 overflow-y-auto p-5">
                {!agentForm ? (
                  <div className="h-full flex flex-col items-center justify-center text-slate-400 text-xs gap-2">
                    <Users className="w-8 h-8 text-slate-600" />
                    <p>Pilih agent di sebelah kiri untuk edit profil, cookie Muse, & fallback API.</p>
                  </div>
                ) : (
                  <div className="space-y-4">
                    <div className="flex items-center justify-between gap-2 min-h-[28px]">
                      <h3 className="text-sm font-black text-white">
                        {agentForm.id ? `Edit ${agentForm.name}` : "Agent Baru"}
                      </h3>
                      {selectedRank === 0 && (
                        <span className="px-2.5 py-1 rounded-full bg-amber-500/15 border border-amber-400/40 text-amber-300 text-[10.5px] font-bold flex items-center gap-1">
                          <Crown className="w-3 h-3" /> Commander
                        </span>
                      )}
                    </div>

                    {/* Avatar Image Import */}
                    <div className="flex items-center gap-4 p-3 rounded-xl bg-slate-950/80 border border-slate-800">
                      <div
                        className="w-16 h-16 rounded-full overflow-hidden border-2 shrink-0 shadow-lg"
                        style={{ borderColor: agentForm.color }}
                      >
                        <AgentAvatar
                          name={agentForm.name || "Agent"}
                          image={agentForm.avatarImage}
                          color={agentForm.color}
                          sizeClass="w-full h-full"
                          textClass="text-lg"
                        />
                      </div>
                      <div className="flex-1 min-w-0 space-y-1.5">
                        <div className="text-xs font-bold text-slate-200">
                          Foto / Avatar Agent
                        </div>
                        <div className="text-[10.5px] text-slate-400">
                          Import gambar dari Mac (PNG, JPG, WebP) — otomatis dikompresi & disimpan lokal.
                        </div>
                        <div className="flex items-center gap-2">
                          <label className="px-3 py-1.5 rounded-lg bg-cyan-500/20 hover:bg-cyan-500/30 border border-cyan-500/40 text-cyan-200 text-[11px] font-bold flex items-center gap-1.5 cursor-pointer">
                            <ImagePlus className="w-3.5 h-3.5" />
                            Import Pic
                            <input
                              type="file"
                              accept="image/*"
                              className="hidden"
                              onChange={async (e) => {
                                const file = e.target.files?.[0];
                                if (!file) return;
                                try {
                                  const dataUrl = await readImageFileAsDataUrl(file, 256);
                                  setAgentForm({ ...agentForm, avatarImage: dataUrl });
                                } catch (err) {
                                  notify(String(err));
                                }
                                e.target.value = "";
                              }}
                            />
                          </label>
                          {agentForm.avatarImage && (
                            <button
                              onClick={() =>
                                setAgentForm({ ...agentForm, avatarImage: null })
                              }
                              className="px-2.5 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-300 text-[11px] font-semibold cursor-pointer"
                            >
                              Hapus Pic
                            </button>
                          )}
                        </div>
                      </div>
                    </div>

                    {/* Identity Fields — Pixel Aligned */}
                    <div className="grid grid-cols-2 gap-3.5">
                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>Nama</label>
                        </div>
                        <input
                          value={agentForm.name}
                          onChange={(e) =>
                            setAgentForm({ ...agentForm, name: e.target.value })
                          }
                          className={INPUT_CLASS}
                        />
                      </div>
                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>Codename / Nomor</label>
                        </div>
                        <input
                          value={agentForm.codename}
                          onChange={(e) =>
                            setAgentForm({ ...agentForm, codename: e.target.value })
                          }
                          className={`${INPUT_CLASS} font-mono`}
                        />
                      </div>
                    </div>

                    {/* Role & Division Custom Dropdowns — Pixel Aligned */}
                    <div className="grid grid-cols-2 gap-3.5">
                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>Role / Spesialisasi</label>
                          <button
                            type="button"
                            onClick={() => setTab("settings")}
                            className="text-[10px] text-cyan-400 hover:text-cyan-300 cursor-pointer"
                          >
                            + Atur
                          </button>
                        </div>
                        <CustomSelect
                          value={agentForm.role}
                          options={roleOptions}
                          onChange={(v) => setAgentForm({ ...agentForm, role: v })}
                        />
                      </div>
                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>Divisi / Grup di War Room</label>
                          <button
                            type="button"
                            onClick={() => setTab("settings")}
                            className="text-[10px] text-cyan-400 hover:text-cyan-300 cursor-pointer"
                          >
                            + Atur
                          </button>
                        </div>
                        <CustomSelect
                          value={agentForm.division}
                          options={divisionOptions}
                          onChange={(v) => setAgentForm({ ...agentForm, division: v })}
                        />
                      </div>
                    </div>

                    <div>
                      <div className={LABEL_ROW_CLASS}>
                        <label className={LABEL_TEXT_CLASS}>Warna Node</label>
                      </div>
                      <div className="flex items-center gap-2">
                        {COLORS.map((c) => (
                          <button
                            key={c}
                            onClick={() => setAgentForm({ ...agentForm, color: c })}
                            className={`w-6 h-6 rounded-full cursor-pointer transition ${
                              agentForm.color === c
                                ? "ring-2 ring-white scale-110"
                                : "opacity-75 hover:opacity-100"
                            }`}
                            style={{ backgroundColor: c }}
                          />
                        ))}
                      </div>
                    </div>

                    {/* INTEGRATED MUSE ACCOUNT + FALLBACK API SECTION */}
                    <div className="p-3.5 rounded-xl bg-slate-950/90 border border-cyan-500/25 space-y-3.5">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          {linkedAccount?.authStatus === "authenticated" ? (
                            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                          ) : linkedAccount?.hasCookie ? (
                            <ShieldAlert className="w-4 h-4 text-amber-400 shrink-0" />
                          ) : (
                            <KeyRound className="w-4 h-4 text-cyan-400 shrink-0" />
                          )}
                          <div className="min-w-0">
                            <div className="text-xs font-bold text-cyan-200">
                              Akun Muse & Fallback API
                            </div>
                            <div className="text-[10px] text-slate-400 truncate">
                              {linkedAccount?.authStatus === "authenticated"
                                ? `Terhubung (${linkedAccount.quotaText || "authenticated"})`
                                : linkedAccount?.hasCookie
                                ? `Cookie tersimpan (${linkedAccount.authStatus})`
                                : "Belum ada cookie — paste dari muse.ai"}
                            </div>
                          </div>
                        </div>

                        <button
                          type="button"
                          onClick={handleTestCurrentAgentAccount}
                          disabled={testingAcc}
                          className="h-8 px-3 rounded-lg bg-cyan-500/20 hover:bg-cyan-500/30 border border-cyan-500/40 text-cyan-200 text-[11px] font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50 shrink-0"
                        >
                          <RefreshCw
                            className={`w-3.5 h-3.5 ${testingAcc ? "animate-spin" : ""}`}
                          />
                          Test Koneksi
                        </button>
                      </div>

                      {linkedAccount?.lastError && (
                        <div className="text-[10.5px] text-rose-300 bg-rose-500/10 border border-rose-500/25 rounded-lg px-2.5 py-1.5">
                          {linkedAccount.lastError}
                        </div>
                      )}

                      {/* Label Akun Muse + Fallback API — Perfectly Aligned Left & Right */}
                      <div className="grid grid-cols-2 gap-3.5">
                        <div>
                          <div className={LABEL_ROW_CLASS}>
                            <label className={LABEL_TEXT_CLASS}>Label Akun Muse</label>
                          </div>
                          <input
                            value={accLabel}
                            onChange={(e) => setAccLabel(e.target.value)}
                            placeholder={agentForm.name || "Akun Muse"}
                            className={INPUT_CLASS}
                          />
                        </div>
                        <div>
                          <div className={LABEL_ROW_CLASS}>
                            <label className={LABEL_TEXT_CLASS}>Fallback API</label>
                            <button
                              type="button"
                              onClick={() => setShowFallbackManager((s) => !s)}
                              className="text-[10px] text-violet-300 hover:text-violet-200 flex items-center gap-0.5 cursor-pointer font-semibold"
                            >
                              <Zap className="w-3 h-3" />
                              Kelola ({fallbacks.length})
                              {showFallbackManager ? (
                                <ChevronUp className="w-3 h-3" />
                              ) : (
                                <ChevronDown className="w-3 h-3" />
                              )}
                            </button>
                          </div>
                          <CustomSelect
                            value={agentForm.fallbackProviderId || ""}
                            options={fallbackOptions}
                            onChange={(v) =>
                              setAgentForm({
                                ...agentForm,
                                fallbackProviderId: v || null,
                              })
                            }
                          />
                        </div>
                      </div>

                      {/* Collapsible Inline Fallback API Manager */}
                      {showFallbackManager && (
                        <div className="p-3 rounded-xl bg-violet-950/25 border border-violet-500/35 space-y-3">
                          <div className="flex items-center justify-between">
                            <span className="text-[11px] font-bold text-violet-200 flex items-center gap-1.5">
                              <Zap className="w-3.5 h-3.5 text-violet-400" />
                              Kelola Fallback API Providers
                            </span>
                            <button
                              type="button"
                              onClick={() => setShowFallbackManager(false)}
                              className="text-slate-400 hover:text-white cursor-pointer"
                            >
                              <X className="w-3.5 h-3.5" />
                            </button>
                          </div>

                          {fallbacks.length > 0 && (
                            <div className="space-y-1.5">
                              {fallbacks.map((fb) => (
                                <div
                                  key={fb.id}
                                  onClick={() => {
                                    setFbId(fb.id);
                                    setFbName(fb.name);
                                    setFbKind(fb.kind);
                                    setFbBaseUrl(fb.baseUrl);
                                    setFbModel(fb.model);
                                    setFbApiKey("");
                                    setFbDefault(fb.isDefault);
                                  }}
                                  className="px-2.5 py-1.5 rounded-lg bg-slate-900/90 border border-slate-800 hover:border-violet-400/50 cursor-pointer flex items-center justify-between gap-2"
                                >
                                  <div className="min-w-0">
                                    <span className="text-[11px] font-bold text-slate-100">
                                      {fb.name}
                                    </span>{" "}
                                    <span className="text-[10px] font-mono text-slate-400">
                                      ({fb.model})
                                    </span>
                                    {fb.isDefault && (
                                      <span className="ml-1.5 px-1.5 py-0.2 rounded bg-violet-500/20 text-violet-300 text-[9px] font-bold">
                                        DEFAULT
                                      </span>
                                    )}
                                  </div>
                                  <button
                                    type="button"
                                    onClick={async (e) => {
                                      e.stopPropagation();
                                      await api.deleteFallbackProvider(fb.id);
                                      await onRefresh();
                                    }}
                                    className="p-1 text-slate-500 hover:text-rose-400 cursor-pointer"
                                  >
                                    <Trash2 className="w-3 h-3" />
                                  </button>
                                </div>
                              ))}
                            </div>
                          )}

                          <div className="flex flex-wrap gap-1">
                            {FALLBACK_PRESETS.map((p) => (
                              <button
                                key={p.label}
                                type="button"
                                onClick={() => {
                                  setFbId(null);
                                  setFbName(p.label);
                                  setFbKind(p.kind);
                                  setFbBaseUrl(p.baseUrl);
                                  setFbModel(p.model);
                                }}
                                className="px-2 py-0.5 rounded-md bg-slate-900 hover:bg-slate-800 border border-slate-700 text-[10px] text-violet-300 cursor-pointer"
                              >
                                + {p.label}
                              </button>
                            ))}
                          </div>

                          <div className="grid grid-cols-2 gap-2.5">
                            <input
                              value={fbName}
                              onChange={(e) => setFbName(e.target.value)}
                              placeholder="Nama Provider (mis. Gemini)"
                              className={INPUT_CLASS}
                            />
                            <CustomSelect
                              value={fbKind}
                              options={[
                                { value: "openai_compatible", label: "OpenAI-Compatible" },
                                { value: "gemini", label: "Google Gemini Native" },
                              ]}
                              onChange={setFbKind}
                            />
                            <input
                              value={fbBaseUrl}
                              onChange={(e) => setFbBaseUrl(e.target.value)}
                              placeholder="Base URL"
                              className={`${INPUT_CLASS} font-mono`}
                            />
                            <input
                              value={fbModel}
                              onChange={(e) => setFbModel(e.target.value)}
                              placeholder="Model (mis. gemini-2.5-flash)"
                              className={`${INPUT_CLASS} font-mono`}
                            />
                          </div>

                          <div className="flex items-center gap-2.5">
                            <input
                              type="password"
                              value={fbApiKey}
                              onChange={(e) => setFbApiKey(e.target.value)}
                              placeholder="API Key (kosongkan untuk Ollama lokal)"
                              className={`flex-1 ${INPUT_CLASS} font-mono`}
                            />
                            <label className="flex items-center gap-1.5 text-[11px] text-slate-300 shrink-0 cursor-pointer">
                              <input
                                type="checkbox"
                                checked={fbDefault}
                                onChange={(e) => setFbDefault(e.target.checked)}
                              />
                              Default
                            </label>
                            <button
                              type="button"
                              onClick={handleSaveFallback}
                              className="h-9 px-3.5 rounded-xl bg-violet-500 hover:bg-violet-400 text-slate-950 font-black text-xs cursor-pointer shrink-0"
                            >
                              Simpan API
                            </button>
                          </div>
                        </div>
                      )}

                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>
                            Cookie Muse{" "}
                            {linkedAccount?.hasCookie
                              ? "(kosongkan jika tidak ingin mengganti)"
                              : "(cookies.txt / JSON / Cookie header)"}
                          </label>
                        </div>
                        <textarea
                          rows={3}
                          value={accCookie}
                          onChange={(e) => setAccCookie(e.target.value)}
                          placeholder="Paste cookies.txt, JSON array, atau Cookie: datr=...; hatch_sess=..."
                          className="w-full rounded-xl bg-slate-950/95 border border-slate-700/80 focus:border-cyan-500/70 focus:outline-none px-3 py-2 text-[11px] font-mono text-cyan-200"
                        />
                      </div>

                      <div>
                        <div className={LABEL_ROW_CLASS}>
                          <label className={LABEL_TEXT_CLASS}>
                            Proxy Per-Akun (Opsional — HTTP / SOCKS5)
                          </label>
                        </div>
                        <input
                          value={accProxy}
                          onChange={(e) => setAccProxy(e.target.value)}
                          placeholder="Kosongkan untuk koneksi langsung, atau http://127.0.0.1:7890"
                          className={`${INPUT_CLASS} font-mono`}
                        />
                      </div>
                    </div>

                    {/* System Prompt */}
                    <div>
                      <div className={LABEL_ROW_CLASS}>
                        <label className={LABEL_TEXT_CLASS}>
                          System Prompt / Persona Role
                        </label>
                      </div>
                      <textarea
                        rows={4}
                        value={agentForm.systemPrompt}
                        onChange={(e) =>
                          setAgentForm({ ...agentForm, systemPrompt: e.target.value })
                        }
                        className="w-full rounded-xl bg-slate-950/95 border border-slate-700/80 focus:border-cyan-500/70 focus:outline-none px-3 py-2 text-xs text-white leading-relaxed"
                      />
                    </div>

                    <div className="flex justify-end gap-2 pt-1">
                      <button
                        onClick={() => loadAgentIntoForm(null)}
                        className="h-9 px-4 rounded-xl bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs font-bold cursor-pointer"
                      >
                        Cancel
                      </button>
                      <button
                        onClick={handleSaveAgentAndAccount}
                        className="h-9 px-5 rounded-xl bg-cyan-500 hover:bg-cyan-400 text-slate-950 text-xs font-black cursor-pointer"
                      >
                        Simpan Agent & Cookie
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          {/* TAB 2: SETTINGS — Full Width */}
          {tab === "settings" && (
            <div className="flex-1 w-full overflow-y-auto p-6 space-y-5">
              <div className="grid grid-cols-3 gap-3.5">
                <div>
                  <div className={LABEL_ROW_CLASS}>
                    <label className={LABEL_TEXT_CLASS}>Nama Tim</label>
                  </div>
                  <input
                    value={settingsDraft.teamName}
                    onChange={(e) =>
                      setSettingsDraft({ ...settingsDraft, teamName: e.target.value })
                    }
                    placeholder="Genei Ryodan"
                    className={`${INPUT_CLASS} font-bold`}
                  />
                </div>
                <div>
                  <div className={LABEL_ROW_CLASS}>
                    <label className={LABEL_TEXT_CLASS}>Nama Owner</label>
                  </div>
                  <input
                    value={settingsDraft.ownerName}
                    onChange={(e) =>
                      setSettingsDraft({ ...settingsDraft, ownerName: e.target.value })
                    }
                    className={INPUT_CLASS}
                  />
                </div>
                <div>
                  <div className={LABEL_ROW_CLASS}>
                    <label className={LABEL_TEXT_CLASS}>Jabatan / Title</label>
                  </div>
                  <input
                    value={settingsDraft.ownerTitle}
                    onChange={(e) =>
                      setSettingsDraft({ ...settingsDraft, ownerTitle: e.target.value })
                    }
                    className={INPUT_CLASS}
                  />
                </div>
              </div>

              <div className="flex items-center gap-4 p-3 rounded-xl bg-slate-950/80 border border-slate-800">
                <div className="w-12 h-12 rounded-full overflow-hidden border-2 border-cyan-400/70 shrink-0">
                  <AgentAvatar
                    name={settingsDraft.ownerName}
                    image={settingsDraft.ownerAvatarImage}
                    color="#38bdf8"
                    sizeClass="w-full h-full"
                    textClass="text-sm"
                  />
                </div>
                <div className="flex-1">
                  <div className="text-xs font-bold text-slate-200">
                    Foto Profil Owner / Boss Node
                  </div>
                  <div className="mt-1.5 flex items-center gap-2">
                    <label className="px-3 py-1 rounded-lg bg-cyan-500/20 hover:bg-cyan-500/30 border border-cyan-500/40 text-cyan-200 text-[11px] font-bold flex items-center gap-1.5 cursor-pointer">
                      <ImagePlus className="w-3.5 h-3.5" />
                      Import Pic Owner
                      <input
                        type="file"
                        accept="image/*"
                        className="hidden"
                        onChange={async (e) => {
                          const file = e.target.files?.[0];
                          if (!file) return;
                          try {
                            const dataUrl = await readImageFileAsDataUrl(file, 256);
                            setSettingsDraft({ ...settingsDraft, ownerAvatarImage: dataUrl });
                          } catch (err) {
                            notify(String(err));
                          }
                          e.target.value = "";
                        }}
                      />
                    </label>
                    {settingsDraft.ownerAvatarImage && (
                      <button
                        onClick={() =>
                          setSettingsDraft({ ...settingsDraft, ownerAvatarImage: null })
                        }
                        className="px-2.5 py-1 rounded-lg bg-slate-800 text-slate-300 text-[11px] cursor-pointer"
                      >
                        Hapus
                      </button>
                    )}
                  </div>
                </div>
              </div>

              {/* Role & Division Master Lists — Symmetrical 2-Column Grid */}
              <div className="grid grid-cols-2 gap-3.5">
                <div className="p-3.5 rounded-xl bg-slate-950/80 border border-slate-800 flex flex-col justify-between gap-3">
                  <div className="space-y-2.5">
                    <div className="text-xs font-bold text-cyan-200">
                      Daftar Role (Dropdown di Tab Agents)
                    </div>
                    <div className="flex flex-wrap gap-1.5 max-h-36 overflow-y-auto">
                      {(settingsDraft.availableRoles || []).map((role) => (
                        <span
                          key={role}
                          className="px-2 py-0.5 rounded-lg bg-slate-900 border border-slate-700 text-[11px] text-slate-200 flex items-center gap-1"
                        >
                          {role}
                          <button
                            type="button"
                            onClick={() =>
                              setSettingsDraft({
                                ...settingsDraft,
                                availableRoles: (settingsDraft.availableRoles || []).filter(
                                  (r) => r !== role
                                ),
                              })
                            }
                            className="text-slate-500 hover:text-rose-400 cursor-pointer"
                          >
                            <X className="w-3 h-3" />
                          </button>
                        </span>
                      ))}
                    </div>
                  </div>
                  <div className="flex gap-2">
                    <input
                      value={newRoleInput}
                      onChange={(e) => setNewRoleInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          handleAddRole();
                        }
                      }}
                      placeholder="Tambah role baru..."
                      className={`flex-1 ${INPUT_CLASS}`}
                    />
                    <button
                      type="button"
                      onClick={handleAddRole}
                      className="h-9 px-3 rounded-xl bg-cyan-500/20 hover:bg-cyan-500/30 border border-cyan-500/40 text-cyan-200 text-xs font-bold cursor-pointer shrink-0"
                    >
                      + Tambah
                    </button>
                  </div>
                </div>

                <div className="p-3.5 rounded-xl bg-slate-950/80 border border-slate-800 flex flex-col justify-between gap-3">
                  <div className="space-y-2.5">
                    <div className="text-xs font-bold text-violet-200">
                      Daftar Divisi / Grup (Dropdown di Tab Agents)
                    </div>
                    <div className="flex flex-wrap gap-1.5 max-h-36 overflow-y-auto">
                      {(settingsDraft.availableDivisions || []).map((div) => (
                        <span
                          key={div}
                          className="px-2 py-0.5 rounded-lg bg-slate-900 border border-slate-700 text-[11px] text-slate-200 flex items-center gap-1"
                        >
                          {div}
                          <button
                            type="button"
                            onClick={() =>
                              setSettingsDraft({
                                ...settingsDraft,
                                availableDivisions: (settingsDraft.availableDivisions || []).filter(
                                  (d) => d !== div
                                ),
                              })
                            }
                            className="text-slate-500 hover:text-rose-400 cursor-pointer"
                          >
                            <X className="w-3 h-3" />
                          </button>
                        </span>
                      ))}
                    </div>
                  </div>
                  <div className="flex gap-2">
                    <input
                      value={newDivInput}
                      onChange={(e) => setNewDivInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          handleAddDivision();
                        }
                      }}
                      placeholder="Tambah divisi / grup..."
                      className={`flex-1 ${INPUT_CLASS}`}
                    />
                    <button
                      type="button"
                      onClick={handleAddDivision}
                      className="h-9 px-3 rounded-xl bg-violet-500/20 hover:bg-violet-500/30 border border-violet-500/40 text-violet-200 text-xs font-bold cursor-pointer shrink-0"
                    >
                      + Tambah
                    </button>
                  </div>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3.5">
                <div>
                  <label className={LABEL_TEXT_CLASS}>
                    Max Parallel Agents ({settingsDraft.maxConcurrency})
                  </label>
                  <input
                    type="range"
                    min={1}
                    max={15}
                    value={settingsDraft.maxConcurrency}
                    onChange={(e) =>
                      setSettingsDraft({
                        ...settingsDraft,
                        maxConcurrency: Number(e.target.value),
                      })
                    }
                    className="mt-2 w-full accent-cyan-400"
                  />
                  <p className="text-[10px] text-slate-500">
                    Batasi koneksi paralel bersamaan agar 10+ akun Muse tidak kena rate-limit IP.
                  </p>
                </div>
                <div>
                  <label className={LABEL_TEXT_CLASS}>
                    Stagger Delay ({settingsDraft.staggerMs} ms)
                  </label>
                  <input
                    type="range"
                    min={0}
                    max={2000}
                    step={50}
                    value={settingsDraft.staggerMs}
                    onChange={(e) =>
                      setSettingsDraft({
                        ...settingsDraft,
                        staggerMs: Number(e.target.value),
                      })
                    }
                    className="mt-2 w-full accent-cyan-400"
                  />
                  <p className="text-[10px] text-slate-500">
                    Jeda antar pengiriman agar sinyal terlihat mengalir rapi & aman.
                  </p>
                </div>
              </div>

              <div className="space-y-3 pt-2">
                <label className="flex items-start gap-3 p-3 rounded-xl bg-amber-500/10 border border-amber-500/35 cursor-pointer">
                  <input
                    type="checkbox"
                    className="mt-0.5"
                    checked={settingsDraft.sandboxMode}
                    onChange={(e) =>
                      setSettingsDraft({
                        ...settingsDraft,
                        sandboxMode: e.target.checked,
                      })
                    }
                  />
                  <div>
                    <div className="text-xs font-bold text-amber-200 flex items-center gap-1.5">
                      <Sparkles className="w-3.5 h-3.5" /> Sandbox Demo Mode (Simulasi Tanpa Cookie)
                    </div>
                    <div className="text-[11px] text-amber-200/75">
                      Aktifkan jika ingin melihat animasi War Room sebelum memasukkan semua cookie Muse.
                    </div>
                  </div>
                </label>

                <label className="flex items-center gap-3 text-xs text-slate-200 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={settingsDraft.autoFallback}
                    onChange={(e) =>
                      setSettingsDraft({
                        ...settingsDraft,
                        autoFallback: e.target.checked,
                      })
                    }
                  />
                  Auto-Fallback ke provider API cadangan jika akun Muse expired / error
                </label>

                <label className="flex items-center gap-3 text-xs text-slate-200 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={settingsDraft.injectSharedNotes}
                    onChange={(e) =>
                      setSettingsDraft({
                        ...settingsDraft,
                        injectSharedNotes: e.target.checked,
                      })
                    }
                  />
                  Otomatis sertakan Shared Memory yang di-pin ke konteks diskusi
                </label>
              </div>

              <div className="p-3 rounded-xl bg-slate-950 border border-slate-800 flex items-center gap-2.5 text-[11px] text-slate-400">
                <Database className="w-4 h-4 text-emerald-400 shrink-0" />
                <div className="min-w-0">
                  <div className="font-bold text-slate-200">
                    SQLite Local DB (WAL + Keychain AES-256-GCM)
                  </div>
                  <div className="font-mono text-[10px] truncate">{dbPath}</div>
                </div>
              </div>

              <button
                onClick={handleSaveSettings}
                className="h-10 px-6 rounded-xl bg-cyan-500 hover:bg-cyan-400 text-slate-950 font-black text-xs cursor-pointer"
              >
                Save Settings
              </button>
            </div>
          )}
        </div>

        {/* Delete Agent Confirmation Dialog Overlay */}
        {confirmDeleteAgent && (
          <div className="absolute inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-4">
            <div className="w-full max-w-sm rounded-2xl bg-[#0c1222] border border-rose-500/40 p-5 shadow-2xl space-y-4">
              <div className="flex items-start gap-3">
                <div className="w-10 h-10 rounded-xl bg-rose-500/15 border border-rose-500/35 flex items-center justify-center shrink-0">
                  <AlertTriangle className="w-5 h-5 text-rose-400" />
                </div>
                <div>
                  <h4 className="text-sm font-black text-white">
                    Yakin ingin menghapus agent?
                  </h4>
                  <p className="text-xs text-slate-400 mt-1 leading-relaxed">
                    Agent <strong className="text-slate-100">{confirmDeleteAgent.name}</strong>{" "}
                    beserta profil & cookie Muse yang terhubung akan dihapus permanen.
                  </p>
                </div>
              </div>
              <div className="flex justify-end gap-2">
                <button
                  onClick={() => setConfirmDeleteAgent(null)}
                  className="h-9 px-4 rounded-xl bg-slate-800 hover:bg-slate-700 text-slate-200 text-xs font-bold cursor-pointer"
                >
                  Batal
                </button>
                <button
                  onClick={executeDeleteAgent}
                  className="h-9 px-4 rounded-xl bg-rose-500 hover:bg-rose-400 text-white text-xs font-black cursor-pointer"
                >
                  Ya, Hapus
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
