import React, { useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  BookmarkPlus,
  BookOpen,
  Check,
  ChevronDown,
  Flame,
  Hash,
  Layers,
  MessageSquare,
  Pause,
  Pin,
  Play,
  Plus,
  Sliders,
  Square,
  Trash2,
  Users,
  Zap,
} from "lucide-react";
import type { Agent, ChatMessage, Room, SharedNote } from "../types";
import { AgentAvatar } from "./AgentAvatar";
import { CustomSelect } from "./CustomSelect";

interface DiscussionDrawerProps {
  rooms: Room[];
  activeRoom?: Room;
  agents: Agent[];
  messages: ChatMessage[];
  notes: SharedNote[];
  isRunning: boolean;
  isPaused: boolean;
  currentRound: number;
  maxRounds: number;
  isFullWidth: boolean;
  draftPrompt: string;
  onDraftChange: (v: string) => void;
  onSelectRoom: (roomId: string) => void;
  onCreateRoom: (name: string, topic: string) => Promise<void>;
  onUpdateRoom: (room: Room) => Promise<void>;
  onClearMessages: (roomId: string) => Promise<void>;
  onSendPrompt: (mode: string, maxRounds: number) => Promise<void>;
  onControlRound: (action: "pause" | "resume" | "stop") => Promise<void>;
  onIntervene: (note: string) => Promise<void>;
  onToggleReceipt: (messageId: string, emoji: string) => Promise<void>;
  onSaveNote: (note: SharedNote) => Promise<void>;
  onDeleteNote: (id: string) => Promise<void>;
  onCollapse?: () => void;
}

const MODES = [
  {
    id: "roundtable",
    label: "Roundtable",
    desc: "Commander memecah tugas, seluruh agen bekerja paralel sesuai perannya, lalu hasil akhirnya dirangkum otomatis.",
  },
  {
    id: "parallel",
    label: "Parallel",
    desc: "Semua agen terpilih menjawab serentak secara bersamaan murni dari sudut pandang rolenya masing-masing.",
  },
  {
    id: "debate",
    label: "Debate",
    desc: "Agen berbicara bergantian untuk mengkritisi, menguji kelemahan, dan melengkapi argumen agen sebelumnya.",
  },
  {
    id: "relay",
    label: "A2A Relay",
    desc: "Estafet berurutan — hasil kerja agen pertama otomatis diteruskan menjadi bahan input untuk agen berikutnya.",
  },
];

interface MentionOption {
  id: string;
  tag: string;
  name: string;
  role: string;
  image?: string | null;
  color: string;
  isAll?: boolean;
}

export const DiscussionDrawer: React.FC<DiscussionDrawerProps> = ({
  rooms,
  activeRoom,
  agents,
  messages,
  notes,
  isRunning,
  isPaused,
  currentRound,
  maxRounds,
  isFullWidth,
  draftPrompt,
  onDraftChange,
  onSelectRoom,
  onCreateRoom,
  onUpdateRoom,
  onClearMessages,
  onSendPrompt,
  onControlRound,
  onIntervene,
  onToggleReceipt,
  onSaveNote,
  onDeleteNote,
  onCollapse,
}) => {
  const [tab, setTab] = useState<"chat" | "workspace">("chat");
  const [selectedMode, setSelectedMode] = useState<string>(activeRoom?.mode || "roundtable");
  const [rounds, setRounds] = useState<number>(activeRoom?.maxRounds || 2);
  const [interventionText, setInterventionText] = useState("");
  const [showNewRoom, setShowNewRoom] = useState(false);
  const [newRoomName, setNewRoomName] = useState("");
  const [newRoomTopic, setNewRoomTopic] = useState("");

  // Custom Room Dropdown state
  const [roomMenuOpen, setRoomMenuOpen] = useState(false);
  const roomMenuRef = useRef<HTMLDivElement | null>(null);

  // WhatsApp-style @mention autocomplete state
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [mentionQuery, setMentionQuery] = useState<string | null>(null);
  const [mentionStartIdx, setMentionStartIdx] = useState<number>(0);
  const [mentionActiveIdx, setMentionActiveIdx] = useState<number>(0);

  // New note draft
  const [noteTitle, setNoteTitle] = useState("");
  const [noteBody, setNoteBody] = useState("");

  // Room context draft
  const [roomNameDraft, setRoomNameDraft] = useState(activeRoom?.name || "");
  const [roomTopicDraft, setRoomTopicDraft] = useState(activeRoom?.topic || "");
  const [roomContextDraft, setRoomContextDraft] = useState(activeRoom?.sharedContext || "");
  const [roomCommanderDraft, setRoomCommanderDraft] = useState(activeRoom?.commanderAgentId || "");
  const [fireBlast, setFireBlast] = useState(false);

  const endRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (activeRoom) {
      setSelectedMode(activeRoom.mode || "roundtable");
      setRounds(activeRoom.maxRounds || 2);
      setRoomNameDraft(activeRoom.name);
      setRoomTopicDraft(activeRoom.topic);
      setRoomContextDraft(activeRoom.sharedContext);
      setRoomCommanderDraft(activeRoom.commanderAgentId || "");
    }
  }, [activeRoom?.id]);

  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages.length, messages[messages.length - 1]?.content]);

  // Close custom room dropdown on outside click
  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (roomMenuRef.current && !roomMenuRef.current.contains(e.target as Node)) {
        setRoomMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, []);

  const enabledAgents = useMemo(() => agents.filter((a) => a.enabled), [agents]);

  const mentionCandidates: MentionOption[] = useMemo(() => {
    if (mentionQuery === null) return [];
    const q = mentionQuery.toLowerCase();
    const list: MentionOption[] = [
      {
        id: "__all__",
        tag: "all",
        name: "Semua Agen",
        role: `${enabledAgents.length} anggota aktif`,
        color: "#22d3ee",
        isAll: true,
      },
      ...enabledAgents.map((a) => ({
        id: a.id,
        tag: a.name.split(/\s+/)[0] || a.name,
        name: a.name,
        role: `${a.role} • ${a.codename}`,
        image: a.avatarImage,
        color: a.color,
      })),
    ];
    if (!q) return list;
    return list.filter(
      (item) =>
        item.tag.toLowerCase().includes(q) ||
        item.name.toLowerCase().includes(q) ||
        item.role.toLowerCase().includes(q)
    );
  }, [mentionQuery, enabledAgents]);

  useEffect(() => {
    setMentionActiveIdx(0);
  }, [mentionQuery]);

  const updateMentionState = (value: string, cursorPos: number) => {
    const beforeCursor = value.slice(0, cursorPos);
    const match = beforeCursor.match(/(?:^|\s)@([^\s@]*)$/);
    if (match) {
      const fullAtIdx = beforeCursor.lastIndexOf("@");
      setMentionStartIdx(fullAtIdx);
      setMentionQuery(match[1] ?? "");
    } else {
      setMentionQuery(null);
    }
  };

  const applyMention = (opt: MentionOption) => {
    const el = textareaRef.current;
    const cursorPos = el?.selectionStart ?? draftPrompt.length;
    const prefix = draftPrompt.slice(0, mentionStartIdx);
    const suffix = draftPrompt.slice(cursorPos);
    const inserted = `@${opt.tag} `;
    const next = `${prefix}${inserted}${suffix}`;
    onDraftChange(next);
    setMentionQuery(null);
    requestAnimationFrame(() => {
      if (el) {
        const nextCursor = prefix.length + inserted.length;
        el.focus();
        el.setSelectionRange(nextCursor, nextCursor);
      }
    });
  };

  const handleSend = async () => {
    if (!draftPrompt.trim() || !activeRoom) return;
    setMentionQuery(null);
    setFireBlast(true);
    window.setTimeout(() => setFireBlast(false), 480);
    await onSendPrompt(selectedMode, rounds);
  };

  const handlePinMessageToNotes = async (msg: ChatMessage) => {
    await onSaveNote({
      id: "",
      roomId: activeRoom?.id || null,
      title: `${msg.agentName || "Owner"} — ${new Date().toLocaleTimeString("en-GB", {
        hour: "2-digit",
        minute: "2-digit",
      })}`,
      content: msg.content,
      tags: msg.mode || "decision",
      pinned: true,
      createdAt: "",
      updatedAt: "",
    });
    setTab("workspace");
  };

  const handleCreateNote = async () => {
    if (!noteTitle.trim() || !noteBody.trim()) return;
    await onSaveNote({
      id: "",
      roomId: activeRoom?.id || null,
      title: noteTitle.trim(),
      content: noteBody.trim(),
      tags: "manual",
      pinned: true,
      createdAt: "",
      updatedAt: "",
    });
    setNoteTitle("");
    setNoteBody("");
  };

  const handleCreateRoomSubmit = async () => {
    if (!newRoomName.trim()) return;
    await onCreateRoom(newRoomName.trim(), newRoomTopic.trim());
    setNewRoomName("");
    setNewRoomTopic("");
    setShowNewRoom(false);
  };

  return (
    <aside
      className={`h-full flex flex-col border-l border-slate-800/80 bg-[#070b16] ${
        isFullWidth ? "flex-1" : "w-[430px] xl:w-[470px] shrink-0"
      }`}
    >
      {/* Header with Sleek Custom Room Dropdown */}
      <div className="px-3.5 py-2.5 border-b border-slate-800/80 flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0 flex-1">
          <div ref={roomMenuRef} className="relative min-w-0 max-w-[215px] flex-1">
            <button
              onClick={() => setRoomMenuOpen((o) => !o)}
              className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl bg-slate-900/95 hover:bg-slate-800/90 border border-slate-700/80 hover:border-cyan-500/45 transition cursor-pointer shadow-sm"
            >
              <div className="flex items-center gap-1.5 min-w-0">
                <Hash className="w-3.5 h-3.5 text-cyan-400 shrink-0" />
                <span className="text-xs font-bold text-slate-100 truncate">
                  {activeRoom?.name || "Pilih Room"}
                </span>
              </div>
              <ChevronDown
                className={`w-3.5 h-3.5 text-slate-400 shrink-0 transition-transform ${
                  roomMenuOpen ? "rotate-180 text-cyan-300" : ""
                }`}
              />
            </button>

            {roomMenuOpen && (
              <div className="absolute left-0 top-full mt-1.5 w-72 rounded-2xl bg-[#0b1120]/98 backdrop-blur-xl border border-slate-700/80 shadow-[0_18px_45px_rgba(0,0,0,0.65)] p-1.5 z-50">
                <div className="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider text-slate-500 flex items-center justify-between">
                  <span>Channels ({rooms.length})</span>
                  <button
                    onClick={() => {
                      setRoomMenuOpen(false);
                      setShowNewRoom(true);
                    }}
                    className="text-cyan-400 hover:text-cyan-300 flex items-center gap-0.5 cursor-pointer"
                  >
                    <Plus className="w-3 h-3" /> Baru
                  </button>
                </div>
                <div className="max-h-72 overflow-y-auto space-y-0.5 mt-0.5">
                  {rooms.map((r) => {
                    const isActive = r.id === activeRoom?.id;
                    return (
                      <button
                        key={r.id}
                        onClick={() => {
                          onSelectRoom(r.id);
                          setRoomMenuOpen(false);
                        }}
                        className={`w-full text-left px-2.5 py-2 rounded-xl flex items-start justify-between gap-2 transition cursor-pointer ${
                          isActive
                            ? "bg-cyan-500/15 border border-cyan-500/35"
                            : "hover:bg-slate-800/75 border border-transparent"
                        }`}
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <Hash
                              className={`w-3.5 h-3.5 shrink-0 ${
                                isActive ? "text-cyan-300" : "text-slate-500"
                              }`}
                            />
                            <span
                              className={`text-xs font-bold truncate ${
                                isActive ? "text-cyan-100" : "text-slate-200"
                              }`}
                            >
                              {r.name}
                            </span>
                          </div>
                          {r.topic && (
                            <div className="text-[10px] text-slate-400 truncate pl-5 mt-0.5">
                              {r.topic}
                            </div>
                          )}
                        </div>
                        {isActive && (
                          <Check className="w-3.5 h-3.5 text-cyan-400 shrink-0 mt-0.5" />
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </div>

          <button
            onClick={() => setShowNewRoom((s) => !s)}
            className="p-1.5 rounded-xl bg-slate-900 hover:bg-slate-800 border border-slate-700/80 text-cyan-300 cursor-pointer shrink-0"
            title="Buat Room Baru"
          >
            <Plus className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            onClick={() => setTab("chat")}
            className={`px-2.5 py-1.5 rounded-lg text-[11px] font-semibold flex items-center gap-1 cursor-pointer transition ${
              tab === "chat"
                ? "bg-cyan-500/20 text-cyan-200 border border-cyan-500/40"
                : "text-slate-400 hover:text-slate-100 hover:bg-slate-800/70 border border-transparent"
            }`}
          >
            <MessageSquare className="w-3 h-3" /> Chat
          </button>
          <button
            onClick={() => setTab("workspace")}
            className={`px-2.5 py-1.5 rounded-lg text-[11px] font-semibold flex items-center gap-1 cursor-pointer transition ${
              tab === "workspace"
                ? "bg-amber-500/20 text-amber-200 border border-amber-500/40"
                : "text-slate-400 hover:text-slate-100 hover:bg-slate-800/70 border border-transparent"
            }`}
            title="Pengaturan Channel & Shared Memory"
          >
            <BookOpen className="w-3 h-3" /> Memory ({notes.length})
          </button>
        </div>
      </div>

      {/* Inline New Room Creator */}
      {showNewRoom && (
        <div className="p-3 bg-slate-900/90 border-b border-slate-800 flex flex-col gap-2">
          <input
            value={newRoomName}
            onChange={(e) => setNewRoomName(e.target.value)}
            placeholder="Nama room baru (mis. konten-tiktok)..."
            className="w-full bg-slate-950 border border-slate-700 rounded-lg px-2.5 py-1.5 text-xs text-slate-100 focus:outline-none focus:border-cyan-500"
          />
          <div className="flex gap-2">
            <input
              value={newRoomTopic}
              onChange={(e) => setNewRoomTopic(e.target.value)}
              placeholder="Topik singkat (opsional)..."
              className="flex-1 bg-slate-950 border border-slate-700 rounded-lg px-2.5 py-1.5 text-xs text-slate-100 focus:outline-none focus:border-cyan-500"
            />
            <button
              onClick={handleCreateRoomSubmit}
              className="px-3 py-1.5 rounded-lg bg-cyan-500 hover:bg-cyan-400 text-slate-950 text-xs font-bold cursor-pointer"
            >
              Create
            </button>
          </div>
        </div>
      )}

      {/* TAB 1: LIVE CHAT TRANSCRIPT */}
      {tab === "chat" && (
        <>
          {/* Live Roundtable Controls Banner (when running) */}
          {isRunning && (
            <div className="px-3.5 py-2 bg-cyan-950/50 border-b border-cyan-500/30 flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-xs">
                  <span className="w-2 h-2 rounded-full bg-cyan-400 animate-ping" />
                  <span className="font-bold text-cyan-200">
                    {isPaused
                      ? "Roundtable Paused"
                      : `Live Discussion — Round ${currentRound}/${maxRounds}`}
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  {isPaused ? (
                    <button
                      onClick={() => onControlRound("resume")}
                      className="px-2 py-1 rounded bg-emerald-500/20 hover:bg-emerald-500/30 text-emerald-300 border border-emerald-500/40 text-[11px] font-bold flex items-center gap-1 cursor-pointer"
                    >
                      <Play className="w-3 h-3" /> Resume
                    </button>
                  ) : (
                    <button
                      onClick={() => onControlRound("pause")}
                      className="px-2 py-1 rounded bg-amber-500/20 hover:bg-amber-500/30 text-amber-300 border border-amber-500/40 text-[11px] font-bold flex items-center gap-1 cursor-pointer"
                    >
                      <Pause className="w-3 h-3" /> Pause
                    </button>
                  )}
                  <button
                    onClick={() => onControlRound("stop")}
                    className="px-2 py-1 rounded bg-rose-500/20 hover:bg-rose-500/30 text-rose-300 border border-rose-500/40 text-[11px] font-bold flex items-center gap-1 cursor-pointer"
                  >
                    <Square className="w-3 h-3" /> Stop
                  </button>
                </div>
              </div>

              <div className="flex gap-1.5">
                <input
                  value={interventionText}
                  onChange={(e) => setInterventionText(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && interventionText.trim()) {
                      onIntervene(interventionText.trim());
                      setInterventionText("");
                    }
                  }}
                  placeholder="Nimbrung / arahkan ronde berikutnya (live intervention)..."
                  className="flex-1 bg-slate-950/90 border border-cyan-500/35 rounded-lg px-2.5 py-1 text-[11px] text-slate-100 focus:outline-none focus:border-cyan-400"
                />
                <button
                  onClick={() => {
                    if (!interventionText.trim()) return;
                    onIntervene(interventionText.trim());
                    setInterventionText("");
                  }}
                  className="px-2.5 py-1 rounded-lg bg-amber-400 hover:bg-amber-300 text-slate-950 text-[11px] font-bold cursor-pointer"
                >
                  Steer
                </button>
              </div>
            </div>
          )}

          {/* Message Feed */}
          <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3">
            {messages.length === 0 ? (
              <div className="h-full flex flex-col items-center justify-center text-center px-6 py-12 text-slate-400">
                <div className="w-12 h-12 rounded-2xl bg-cyan-500/10 border border-cyan-500/30 flex items-center justify-center mb-3">
                  <Layers className="w-6 h-6 text-cyan-400" />
                </div>
                <div className="text-sm font-bold text-slate-200 mb-1">
                  #{activeRoom?.name || "War Room"} Siap Berdiskusi
                </div>
                <p className="text-xs leading-relaxed text-slate-400 max-w-xs">
                  Ketik <code className="text-cyan-300">@</code> di kotak chat untuk
                  memanggil agen tertentu seperti di WhatsApp, atau langsung kirim topik
                  ke seluruh tim.
                </p>
              </div>
            ) : (
              messages.map((msg) => {
                const isUser = msg.senderType === "user";
                const color = msg.agentColor || "#38bdf8";
                const providerBadge = msg.providerUsed;
                const matchedAgent = msg.agentId
                  ? agents.find((a) => a.id === msg.agentId)
                  : undefined;
                return (
                  <div
                    key={msg.id}
                    className={`rounded-xl p-3 border transition ${
                      isUser
                        ? "bg-sky-950/35 border-sky-500/35 ml-5"
                        : "bg-slate-900/75 border-slate-800/90"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 mb-1.5">
                      <div className="flex items-center gap-2 min-w-0">
                        {isUser ? (
                          <span
                            className="w-2.5 h-2.5 rounded-full shrink-0"
                            style={{ backgroundColor: color }}
                          />
                        ) : (
                          <div
                            className="w-6 h-6 rounded-full overflow-hidden border shrink-0"
                            style={{ borderColor: color }}
                          >
                            <AgentAvatar
                              name={matchedAgent?.name || msg.agentName || "Agent"}
                              image={matchedAgent?.avatarImage}
                              color={color}
                              sizeClass="w-full h-full"
                              textClass="text-[9px]"
                            />
                          </div>
                        )}
                        <span className="text-xs font-bold text-slate-100 truncate">
                          {matchedAgent?.name || msg.agentName || "Owner"}
                        </span>
                        {msg.agentRole && (
                          <span className="text-[10px] text-slate-400 truncate hidden sm:inline">
                            {msg.agentRole}
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5 shrink-0">
                        {msg.roundNum > 0 && (
                          <span className="px-1.5 py-0.5 rounded bg-slate-800 text-slate-300 font-mono text-[9px]">
                            R{msg.roundNum}
                          </span>
                        )}
                        {providerBadge && providerBadge !== "user" && (
                          <span
                            className={`px-1.5 py-0.5 rounded font-mono text-[9px] uppercase ${
                              providerBadge === "muse"
                                ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30"
                                : providerBadge.startsWith("fallback")
                                ? "bg-violet-500/15 text-violet-300 border border-violet-500/30"
                                : providerBadge === "sandbox"
                                ? "bg-amber-500/15 text-amber-300 border border-amber-500/30"
                                : providerBadge === "error"
                                ? "bg-rose-500/15 text-rose-300 border border-rose-500/30"
                                : "bg-cyan-500/15 text-cyan-300 animate-pulse"
                            }`}
                          >
                            {providerBadge}
                          </span>
                        )}
                        {msg.latencyMs != null && (
                          <span className="text-[9px] font-mono text-slate-500">
                            {(msg.latencyMs / 1000).toFixed(1)}s
                          </span>
                        )}
                        <button
                          onClick={() => handlePinMessageToNotes(msg)}
                          className="p-1 rounded hover:bg-slate-800 text-slate-500 hover:text-amber-300 cursor-pointer"
                          title="Simpan ke Shared Memory"
                        >
                          <BookmarkPlus className="w-3 h-3" />
                        </button>
                      </div>
                    </div>

                    <div className="text-xs text-slate-200 leading-relaxed md-prose break-words">
                      {msg.content ? (
                        <ReactMarkdown remarkPlugins={[remarkGfm]}>
                          {msg.content}
                        </ReactMarkdown>
                      ) : (
                        <span className="text-cyan-400/80 italic animate-pulse">
                          Thinking & connecting…
                        </span>
                      )}
                    </div>

                    {/* Per-Message Receipts */}
                    <div className="mt-2 pt-1.5 border-t border-slate-800/50 flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1">
                        {(["👀", "📥", "✅"] as const).map((emoji) => {
                          const active = (msg.receipts || []).includes(emoji);
                          const label =
                            emoji === "👀"
                              ? "Dibaca"
                              : emoji === "📥"
                              ? "Diterima"
                              : "Terkonfirmasi / Selesai";
                          return (
                            <button
                              key={emoji}
                              onClick={() => onToggleReceipt(msg.id, emoji)}
                              title={label}
                              className={`px-1.5 py-0.5 rounded-md text-[10px] transition cursor-pointer border ${
                                active
                                  ? "bg-cyan-500/20 border-cyan-400/45 text-cyan-100"
                                  : "bg-slate-950/60 border-slate-800/80 text-slate-500 opacity-60 hover:opacity-100"
                              }`}
                            >
                              {emoji}
                            </button>
                          );
                        })}
                      </div>
                      <span className="text-[9px] font-mono text-slate-600">
                        {new Date(msg.createdAt).toLocaleTimeString("en-GB", {
                          hour: "2-digit",
                          minute: "2-digit",
                        })}
                      </span>
                    </div>
                  </div>
                );
              })
            )}
            <div ref={endRef} />
          </div>

          {/* Composer Footer — Taller Input + WhatsApp-Style @Mention Popup */}
          <div className="relative p-3 border-t border-slate-800/80 bg-[#050812] space-y-2.5">
            {/* WhatsApp-style floating @mention picker */}
            {mentionQuery !== null && mentionCandidates.length > 0 && (
              <div className="absolute left-3 right-3 bottom-full mb-2 rounded-2xl bg-[#0b1120]/98 backdrop-blur-xl border border-cyan-500/35 shadow-[0_-12px_36px_rgba(0,0,0,0.65)] p-1.5 z-40">
                <div className="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider text-cyan-400/80 flex items-center justify-between">
                  <span>Tag Agen</span>
                  <span className="text-slate-500 font-normal">↑↓ pilih • Enter</span>
                </div>
                <div className="max-h-56 overflow-y-auto space-y-0.5">
                  {mentionCandidates.map((opt, idx) => {
                    const selected = idx === mentionActiveIdx;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onMouseDown={(e) => {
                          e.preventDefault();
                          applyMention(opt);
                        }}
                        onMouseEnter={() => setMentionActiveIdx(idx)}
                        className={`w-full px-2.5 py-1.5 rounded-xl flex items-center gap-2.5 text-left transition cursor-pointer ${
                          selected
                            ? "bg-cyan-500/20 border border-cyan-500/40"
                            : "hover:bg-slate-800/70 border border-transparent"
                        }`}
                      >
                        {opt.isAll ? (
                          <div className="w-7 h-7 rounded-full bg-cyan-500/20 border border-cyan-400/50 flex items-center justify-center shrink-0">
                            <Users className="w-3.5 h-3.5 text-cyan-300" />
                          </div>
                        ) : (
                          <div
                            className="w-7 h-7 rounded-full overflow-hidden border shrink-0"
                            style={{ borderColor: opt.color }}
                          >
                            <AgentAvatar
                              name={opt.name}
                              image={opt.image}
                              color={opt.color}
                              sizeClass="w-full h-full"
                              textClass="text-[10px]"
                            />
                          </div>
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <span className="text-xs font-bold text-slate-100 truncate">
                              {opt.name}
                            </span>
                            <span className="text-[10px] font-mono text-cyan-300">
                              @{opt.tag}
                            </span>
                          </div>
                          <div className="text-[10px] text-slate-400 truncate">
                            {opt.role}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {/* Mode Selector + Round Selector with Bright Hover Highlight & Instant Explanation Tooltips */}
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <div className="flex items-center gap-1">
                {MODES.map((m) => (
                  <div key={m.id} className="relative group">
                    <div className="pointer-events-none opacity-0 group-hover:opacity-100 translate-y-1 group-hover:translate-y-0 transition-all duration-150 absolute bottom-full left-0 mb-2 w-60 p-2.5 rounded-xl bg-[#0e172e]/98 backdrop-blur-xl border border-cyan-400/50 shadow-[0_12px_30px_rgba(0,0,0,0.75)] z-50">
                      <div className="text-[11px] font-black text-cyan-200 mb-0.5">
                        Mode {m.label}
                      </div>
                      <div className="text-[10.5px] text-slate-200 leading-relaxed">
                        {m.desc}
                      </div>
                    </div>
                    <button
                      onClick={() => setSelectedMode(m.id)}
                      className={`px-2.5 py-1 rounded-lg text-[10.5px] font-bold transition cursor-pointer ${
                        selectedMode === m.id
                          ? "bg-cyan-500/25 text-cyan-100 border border-cyan-400/70 shadow-[0_0_12px_rgba(34,211,238,0.28)]"
                          : "bg-slate-900/90 text-slate-300 border border-slate-700/80 hover:bg-cyan-500/15 hover:text-white hover:border-cyan-400/55 hover:shadow-[0_0_10px_rgba(34,211,238,0.2)]"
                      }`}
                    >
                      {m.label}
                    </button>
                  </div>
                ))}
              </div>

              {(selectedMode === "roundtable" || selectedMode === "debate") && (
                <div className="relative group flex items-center gap-1.5 text-[10px] text-slate-300">
                  <div className="pointer-events-none opacity-0 group-hover:opacity-100 translate-y-1 group-hover:translate-y-0 transition-all duration-150 absolute bottom-full right-0 mb-2 w-56 p-2.5 rounded-xl bg-[#0e172e]/98 backdrop-blur-xl border border-cyan-400/50 shadow-[0_12px_30px_rgba(0,0,0,0.75)] z-50">
                    <div className="text-[11px] font-black text-cyan-200 mb-0.5">
                      Jumlah Ronde Diskusi
                    </div>
                    <div className="text-[10.5px] text-slate-200 leading-relaxed">
                      Mengatur berapa kali putaran diskusi otomatis (1–5 ronde) yang dijalankan tim.
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 px-2 py-0.5 rounded-lg border border-transparent group-hover:border-cyan-400/45 group-hover:bg-cyan-500/10 transition">
                    <Sliders className="w-3 h-3 text-cyan-400" />
                    <span className="group-hover:text-cyan-100 transition">Rounds:</span>
                    <CustomSelect
                      size="sm"
                      align="right"
                      openDirection="up"
                      menuWidthClass="w-24"
                      className="w-16"
                      value={String(rounds)}
                      options={[1, 2, 3, 4, 5].map((n) => ({
                        value: String(n),
                        label: `${n}x`,
                      }))}
                      onChange={(v) => setRounds(Number(v))}
                    />
                  </div>
                </div>
              )}
            </div>

            {/* Taller Chat Input Box + Interactive Fire Launch Button */}
            <div className="flex items-stretch gap-2.5">
              <textarea
                ref={textareaRef}
                rows={4}
                value={draftPrompt}
                onChange={(e) => {
                  onDraftChange(e.target.value);
                  updateMentionState(e.target.value, e.target.selectionStart ?? e.target.value.length);
                }}
                onClick={(e) => {
                  const target = e.currentTarget;
                  updateMentionState(target.value, target.selectionStart ?? target.value.length);
                }}
                onKeyDown={(e) => {
                  if (mentionQuery !== null && mentionCandidates.length > 0) {
                    if (e.key === "ArrowDown") {
                      e.preventDefault();
                      setMentionActiveIdx((i) => (i + 1) % mentionCandidates.length);
                      return;
                    }
                    if (e.key === "ArrowUp") {
                      e.preventDefault();
                      setMentionActiveIdx(
                        (i) => (i - 1 + mentionCandidates.length) % mentionCandidates.length
                      );
                      return;
                    }
                    if (e.key === "Enter" || e.key === "Tab") {
                      e.preventDefault();
                      applyMention(mentionCandidates[mentionActiveIdx]);
                      return;
                    }
                    if (e.key === "Escape") {
                      e.preventDefault();
                      setMentionQuery(null);
                      return;
                    }
                  }
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    handleSend();
                  }
                }}
                placeholder="Tulis perintah atau ketik @ untuk tag agen... (Enter kirim, Shift+Enter baris baru)"
                className="flex-1 resize-none bg-slate-900/90 border border-slate-700/80 rounded-xl px-3.5 py-2.5 text-xs leading-relaxed text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-cyan-400/75 transition-colors"
              />
              {(() => {
                const canFire = Boolean(draftPrompt.trim() && activeRoom);
                return (
                  <button
                    type="button"
                    onClick={handleSend}
                    disabled={!canFire}
                    aria-label="Fire command to Commander and squad"
                    className={`group relative w-[86px] shrink-0 rounded-xl overflow-visible select-none flex flex-col items-center justify-center gap-1 font-black transition-all duration-150 ${
                      fireBlast ? "fire-btn-blast" : ""
                    } ${
                      canFire
                        ? "bg-gradient-to-br from-amber-400 via-orange-500 to-rose-600 text-slate-950 border border-amber-300/80 shadow-[0_0_22px_rgba(249,115,22,0.42),inset_0_1px_0_rgba(255,255,255,0.45)] hover:brightness-110 hover:-translate-y-0.5 hover:shadow-[0_0_30px_rgba(244,63,94,0.65),0_0_16px_rgba(251,191,36,0.55)] active:scale-95 active:scale-y-90 cursor-pointer"
                        : "bg-slate-900/90 text-slate-500 border border-slate-800 cursor-not-allowed"
                    }`}
                  >
                    {/* Blast shock ring on click */}
                    {fireBlast && (
                      <span className="fire-btn-ring pointer-events-none absolute -inset-1 rounded-2xl border-2 border-amber-300 shadow-[0_0_22px_rgba(251,146,60,0.9)]" />
                    )}

                    {/* Subtle top specular gloss when ready */}
                    {canFire && (
                      <span className="pointer-events-none absolute inset-x-1.5 top-1 h-2.5 rounded-full bg-white/25" />
                    )}

                    <span
                      className={`w-8 h-8 rounded-lg flex items-center justify-center transition-transform duration-150 ${
                        canFire
                          ? "bg-slate-950/20 group-hover:scale-110 group-hover:-rotate-6"
                          : "bg-slate-800/60"
                      }`}
                    >
                      <Flame
                        className={`w-4 h-4 transition-transform ${
                          canFire ? "text-white drop-shadow-[0_0_6px_rgba(255,255,255,0.85)]" : "text-slate-600"
                        }`}
                      />
                    </span>
                    <span className="text-[11px] tracking-wider uppercase leading-none">
                      Fire
                    </span>
                    <span
                      className={`text-[9px] font-mono leading-none ${
                        canFire ? "text-slate-950/75 font-bold" : "text-slate-600"
                      }`}
                    >
                      ↵ Launch
                    </span>
                  </button>
                );
              })()}
            </div>
          </div>
        </>
      )}

      {/* TAB 2: UNIFIED ROOM SETTINGS (TOP) & SHARED MEMORY (BOTTOM) */}
      {tab === "workspace" && (
        <div className="flex-1 overflow-y-auto p-3.5 space-y-5">
          {/* Section A: Pengaturan Channel (ATAS) */}
          {activeRoom && (
            <div className="space-y-3.5">
              <div className="text-[11px] font-black uppercase tracking-wider text-cyan-300">
                Pengaturan Channel #{activeRoom.name}
              </div>

              <div className="space-y-1.5">
                <label className="text-[10px] font-bold uppercase text-slate-400">
                  Room Name
                </label>
                <input
                  value={roomNameDraft}
                  onChange={(e) => setRoomNameDraft(e.target.value)}
                  className="w-full h-9 bg-slate-950 border border-slate-700 rounded-xl px-3 text-xs text-slate-100"
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-[10px] font-bold uppercase text-slate-400">
                  Room Topic
                </label>
                <input
                  value={roomTopicDraft}
                  onChange={(e) => setRoomTopicDraft(e.target.value)}
                  className="w-full h-9 bg-slate-950 border border-slate-700 rounded-xl px-3 text-xs text-slate-100"
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-[10px] font-bold uppercase text-slate-400">
                  Moderator / Commander Agent
                </label>
                <CustomSelect
                  value={roomCommanderDraft}
                  options={[
                    { value: "", label: "Otomatis (Agent #1 di Roster)" },
                    ...agents.map((a) => ({
                      value: a.id,
                      label: a.name,
                      sublabel: a.role,
                    })),
                  ]}
                  onChange={setRoomCommanderDraft}
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-[10px] font-bold uppercase text-slate-400">
                  Shared Room Context (Always sent to agents)
                </label>
                <textarea
                  rows={4}
                  value={roomContextDraft}
                  onChange={(e) => setRoomContextDraft(e.target.value)}
                  placeholder="Deskripsikan background proyek, target audiens, atau aturan main di room ini..."
                  className="w-full bg-slate-950 border border-slate-700 rounded-xl px-3 py-2 text-xs text-slate-100"
                />
              </div>

              <div className="flex gap-2">
                <button
                  onClick={() =>
                    onUpdateRoom({
                      ...activeRoom,
                      name: roomNameDraft.trim() || activeRoom.name,
                      topic: roomTopicDraft.trim(),
                      commanderAgentId: roomCommanderDraft || null,
                      sharedContext: roomContextDraft,
                      mode: selectedMode,
                      maxRounds: rounds,
                    })
                  }
                  className="flex-1 h-9 rounded-xl bg-cyan-500 hover:bg-cyan-400 text-slate-950 font-bold text-xs cursor-pointer flex items-center justify-center gap-1.5"
                >
                  <Zap className="w-3.5 h-3.5" /> Save Room Config
                </button>
                <button
                  onClick={() => onClearMessages(activeRoom.id)}
                  className="h-9 px-3.5 rounded-xl bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/35 text-rose-300 text-xs font-bold cursor-pointer"
                >
                  Clear Chat
                </button>
              </div>
            </div>
          )}

          {/* Section B: Shared Memory (BAWAH) */}
          <div className="pt-4 border-t border-slate-800 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-black uppercase tracking-wider text-amber-300">
                Shared Memory ({notes.length})
              </span>
              <span className="text-[10px] text-slate-500">
                Catatan di-pin otomatis dibaca semua agen
              </span>
            </div>

            <div className="p-3 rounded-xl bg-slate-900/60 border border-slate-800 space-y-2">
              <input
                value={noteTitle}
                onChange={(e) => setNoteTitle(e.target.value)}
                placeholder="Judul keputusan / memori tim..."
                className="w-full h-9 bg-slate-950 border border-slate-700 rounded-xl px-3 text-xs text-slate-100 focus:outline-none focus:border-amber-400"
              />
              <textarea
                rows={3}
                value={noteBody}
                onChange={(e) => setNoteBody(e.target.value)}
                placeholder="Tulis kesimpulan atau konteks yang otomatis dibaca semua agent..."
                className="w-full bg-slate-950 border border-slate-700 rounded-xl px-3 py-2 text-xs text-slate-100 focus:outline-none focus:border-amber-400 resize-none"
              />
              <button
                onClick={handleCreateNote}
                className="w-full h-9 rounded-xl bg-amber-500/20 hover:bg-amber-500/30 border border-amber-500/40 text-amber-200 text-xs font-bold cursor-pointer"
              >
                + Simpan ke Shared Memory
              </button>
            </div>

            <div className="space-y-2">
              {notes.map((n) => (
                <div
                  key={n.id}
                  className="rounded-xl p-3 bg-slate-900/80 border border-slate-800 space-y-1.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      {n.pinned && <Pin className="w-3 h-3 text-amber-400 shrink-0" />}
                      <span className="text-xs font-bold text-slate-100 truncate">
                        {n.title}
                      </span>
                    </div>
                    <div className="flex items-center gap-1">
                      <button
                        onClick={() => onSaveNote({ ...n, pinned: !n.pinned })}
                        className={`p-1 rounded hover:bg-slate-800 cursor-pointer ${
                          n.pinned ? "text-amber-400" : "text-slate-500"
                        }`}
                        title="Toggle Pin (auto-injected to prompts)"
                      >
                        <Pin className="w-3 h-3" />
                      </button>
                      <button
                        onClick={() => onDeleteNote(n.id)}
                        className="p-1 rounded hover:bg-slate-800 text-slate-500 hover:text-rose-400 cursor-pointer"
                        title="Delete Note"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                  <div className="text-[11px] text-slate-300 whitespace-pre-wrap leading-relaxed">
                    {n.content}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </aside>
  );
};
