import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type {
  ActiveBurst,
  ActivePulse,
  Agent,
  BootstrapState,
  ChatMessage,
  FireStrikeEvent,
  LiveAgentStatus,
  Room,
  SharedNote,
  TickerItem,
  WarRoomEvent,
} from "./types";
import { TopMissionBar } from "./components/TopMissionBar";
import { WarRoomCanvas } from "./components/WarRoomCanvas";
import { DiscussionDrawer } from "./components/DiscussionDrawer";
import { FleetManagerModal } from "./components/FleetManagerModal";
import { BottomTicker } from "./components/BottomTicker";

export default function App() {
  const [boot, setBoot] = useState<BootstrapState | null>(null);
  const [activeRoomId, setActiveRoomId] = useState<string>("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [draftPrompt, setDraftPrompt] = useState("");
  const [ownerBubble, setOwnerBubble] = useState<string | undefined>(undefined);

  // Live animation state driven by real Rust events + instant Fire Strike VFX
  const [liveStates, setLiveStates] = useState<Record<string, LiveAgentStatus>>({});
  const [pulses, setPulses] = useState<ActivePulse[]>([]);
  const [bursts, setBursts] = useState<ActiveBurst[]>([]);
  const [fireStrike, setFireStrike] = useState<FireStrikeEvent | null>(null);
  const [activeTargetIds, setActiveTargetIds] = useState<string[]>([]);
  const strikeTimersRef = useRef<number[]>([]);
  const [ticker, setTicker] = useState<TickerItem[]>([]);
  const [roundInfo, setRoundInfo] = useState({
    running: false,
    paused: false,
    currentRound: 0,
    maxRounds: 2,
  });

  // Modal state
  const [managerOpen, setManagerOpen] = useState(false);
  const [managerTab, setManagerTab] = useState<"agents" | "settings">("agents");
  const [editingAgent, setEditingAgent] = useState<Agent | null>(null);

  const refreshBootstrap = useCallback(async () => {
    const data = await api.getBootstrapState();
    setBoot(data);
    setActiveRoomId((prev) => {
      if (prev && data.rooms.some((r) => r.id === prev)) return prev;
      return data.rooms[0]?.id || "";
    });
  }, []);

  useEffect(() => {
    refreshBootstrap()
      .then(() => api.refreshAllQuotas().then(() => refreshBootstrap()))
      .catch(console.error);
  }, [refreshBootstrap]);

  useEffect(() => {
    if (!activeRoomId) return;
    api.getRoomMessages(activeRoomId, 150).then(setMessages).catch(console.error);
  }, [activeRoomId]);

  // Listen to real-time Rust WarRoom events
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api
      .onWarRoomEvent((ev: WarRoomEvent) => {
        switch (ev.type) {
          case "signal_pulse": {
            const p: ActivePulse = {
              id: ev.id,
              fromId: ev.from_id,
              toId: ev.to_id,
              label: ev.label,
              color: ev.color,
              createdAt: Date.now(),
            };
            setPulses((prev) => [...prev.slice(-24), p]);
            setTimeout(() => {
              setPulses((prev) => prev.filter((item) => item.id !== p.id));
            }, 1150);
            break;
          }
          case "broadcast_burst": {
            const b: ActiveBurst = {
              id: ev.id,
              sourceId: ev.source_id,
              label: ev.label,
              color: ev.color,
              createdAt: Date.now(),
            };
            setBursts((prev) => [...prev.slice(-6), b]);
            setTimeout(() => {
              setBursts((prev) => prev.filter((item) => item.id !== b.id));
            }, 1500);
            break;
          }
          case "agent_state": {
            setLiveStates((prev) => ({
              ...prev,
              [ev.agent_id]: {
                state: (ev.state as LiveAgentStatus["state"]) || "idle",
                bubble: ev.bubble ?? prev[ev.agent_id]?.bubble,
                providerUsed: ev.provider_used ?? prev[ev.agent_id]?.providerUsed,
                updatedAt: Date.now(),
              },
            }));
            break;
          }
          case "message_created": {
            setMessages((prev) => {
              if (prev.some((m) => m.id === ev.message.id)) return prev;
              if (activeRoomId && ev.message.roomId !== activeRoomId) return prev;
              return [...prev, ev.message];
            });
            break;
          }
          case "message_delta": {
            setMessages((prev) =>
              prev.map((m) =>
                m.id === ev.message_id ? { ...m, content: ev.content } : m
              )
            );
            break;
          }
          case "message_completed": {
            setMessages((prev) =>
              prev.map((m) =>
                m.id === ev.message_id
                  ? {
                      ...m,
                      content: ev.content,
                      providerUsed: ev.provider_used,
                      latencyMs: ev.latency_ms,
                      receipts: ev.receipts,
                    }
                  : m
              )
            );
            refreshBootstrap().catch(() => {});
            break;
          }
          case "message_receipt_updated": {
            setMessages((prev) =>
              prev.map((m) =>
                m.id === ev.message_id ? { ...m, receipts: ev.receipts } : m
              )
            );
            break;
          }
          case "ticker_log": {
            setTicker((prev) => [
              {
                id: ev.id,
                timestamp: ev.timestamp,
                text: ev.text,
                kind: ev.kind,
              },
              ...prev.slice(0, 29),
            ]);
            break;
          }
          case "round_state": {
            setRoundInfo((prev) => ({
              running: ev.running,
              paused: ev.paused,
              currentRound: ev.current_round || prev.currentRound,
              maxRounds: ev.max_rounds || prev.maxRounds,
            }));
            if (!ev.running) {
              setActiveTargetIds([]);
              // Calm down bubbles after a short delay
              setTimeout(() => {
                setLiveStates((prev) => {
                  const next: Record<string, LiveAgentStatus> = {};
                  for (const [k, v] of Object.entries(prev)) {
                    next[k] = {
                      ...v,
                      state: v.state === "error" ? "error" : "idle",
                    };
                  }
                  return next;
                });
              }, 4500);
            }
            break;
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(console.error);

    return () => {
      if (unlisten) unlisten();
    };
  }, [activeRoomId, refreshBootstrap]);

  const activeRoom = useMemo(
    () => boot?.rooms.find((r) => r.id === activeRoomId) || boot?.rooms[0],
    [boot, activeRoomId]
  );

  useEffect(() => {
    return () => {
      strikeTimersRef.current.forEach((t) => window.clearTimeout(t));
      strikeTimersRef.current = [];
    };
  }, []);

  const resolvePromptTargets = useCallback(
    (prompt: string, mode: string, agents: Agent[]): string[] => {
      const enabled = agents.filter((a) => a.enabled);
      const lower = prompt.toLowerCase();
      if (lower.includes("@all")) {
        return enabled.map((a) => a.id);
      }

      const mentions = Array.from(lower.matchAll(/@([a-z0-9_-]+)/g)).map((m) => m[1]);
      if (mentions.length === 0) {
        return enabled.map((a) => a.id);
      }

      const matched = new Set<string>();
      for (const a of enabled) {
        const fullLower = a.name.toLowerCase();
        const firstLower = fullLower.split(/\s+/)[0] || fullLower;
        const codeLower = a.codename.toLowerCase();
        if (
          mentions.some(
            (m) => m === firstLower || m === fullLower || m === codeLower || fullLower.startsWith(m)
          )
        ) {
          matched.add(a.id);
        }
      }

      if (matched.size === 0) {
        return enabled.map((a) => a.id);
      }

      // If only Commander was tagged in Roundtable mode, also illuminate the whole squad
      const commander = enabled.find((a) => a.isCommander) || enabled[0];
      if (mode === "roundtable" && commander && matched.size === 1 && matched.has(commander.id)) {
        return enabled.map((a) => a.id);
      }

      return Array.from(matched);
    },
    []
  );

  const triggerFireStrike = useCallback(
    (prompt: string, mode: string) => {
      if (!boot) return;
      strikeTimersRef.current.forEach((t) => window.clearTimeout(t));
      strikeTimersRef.current = [];

      const targetIds = resolvePromptTargets(prompt, mode, boot.agents);
      const strikeId = `strike-${Date.now()}`;
      setActiveTargetIds(targetIds);
      setFireStrike({
        id: strikeId,
        targetIds,
        phase: "launch",
        startedAt: Date.now(),
      });

      const tImpact = window.setTimeout(() => {
        setFireStrike((prev) =>
          prev && prev.id === strikeId ? { ...prev, phase: "impact" } : prev
        );
      }, 240);

      const tCascade = window.setTimeout(() => {
        setFireStrike((prev) =>
          prev && prev.id === strikeId ? { ...prev, phase: "cascade" } : prev
        );
      }, 420);

      const tClear = window.setTimeout(() => {
        setFireStrike((prev) => (prev && prev.id === strikeId ? null : prev));
      }, 3900);

      strikeTimersRef.current = [tImpact, tCascade, tClear];
    },
    [boot, resolvePromptTargets]
  );

  const handleSendPrompt = async (mode: string, maxRounds: number) => {
    if (!activeRoom || !draftPrompt.trim()) return;
    const prompt = draftPrompt.trim();
    setDraftPrompt("");
    setOwnerBubble(prompt.length > 140 ? `${prompt.slice(0, 140)}…` : prompt);
    triggerFireStrike(prompt, mode);
    await api.startDiscussion({
      roomId: activeRoom.id,
      prompt,
      mode,
      maxRounds,
    });
  };

  const handleCreateRoom = async (name: string, topic: string) => {
    const created = await api.saveRoom({
      id: "",
      name,
      topic,
      mode: "roundtable",
      commanderAgentId: null,
      maxRounds: 2,
      sharedContext: "",
      createdAt: "",
      updatedAt: "",
    });
    await refreshBootstrap();
    setActiveRoomId(created.id);
  };

  const handleUpdateRoom = async (room: Room) => {
    await api.saveRoom(room);
    await refreshBootstrap();
  };

  const handleClearMessages = async (roomId: string) => {
    await api.clearRoomMessages(roomId);
    setMessages([]);
  };

  const handleSaveNote = async (note: SharedNote) => {
    await api.saveSharedNote(note);
    await refreshBootstrap();
  };

  const handleDeleteNote = async (id: string) => {
    await api.deleteSharedNote(id);
    await refreshBootstrap();
  };

  if (!boot) {
    return (
      <div className="h-screen w-screen bg-[#050811] flex flex-col items-center justify-center text-cyan-300 gap-3">
        <div className="w-10 h-10 rounded-full border-2 border-cyan-400 border-t-transparent animate-spin" />
        <div className="text-xs font-mono tracking-widest uppercase">
          Booting Agents Hub War Room…
        </div>
      </div>
    );
  }

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[#050811] text-slate-100">
      <TopMissionBar
        agents={boot.agents}
        accounts={boot.museAccounts}
        settings={boot.settings}
        onOpenSettings={() => {
          setEditingAgent(null);
          setManagerTab("agents");
          setManagerOpen(true);
        }}
        isRunning={roundInfo.running}
        currentRound={roundInfo.currentRound}
        maxRounds={roundInfo.maxRounds}
        pulseEnergy={pulses.length}
      />

      {/* Main Workspace */}
      <main className="flex-1 flex min-h-0 overflow-hidden relative">
        <WarRoomCanvas
          agents={boot.agents}
          accounts={boot.museAccounts}
          fallbacks={boot.fallbackProviders}
          notes={boot.notes}
          activeRoom={activeRoom}
          settings={boot.settings}
          liveStates={liveStates}
          pulses={pulses}
          bursts={bursts}
          fireStrike={fireStrike}
          activeTargetIds={activeTargetIds}
          ownerBubble={ownerBubble}
          isRunning={roundInfo.running}
          onSelectAgent={(agent) => {
            setEditingAgent(agent);
            setManagerTab("agents");
            setManagerOpen(true);
          }}
          onMentionAgent={(agent) => {
            const firstName = agent.name.split(/\s+/)[0] || agent.name;
            setDrawerOpen(true);
            setDraftPrompt((prev) =>
              prev ? `${prev.trimEnd()} @${firstName} ` : `@${firstName} `
            );
          }}
          onQuickAddAgent={() => {
            setEditingAgent({
              id: "",
              name: `Agent-${boot.agents.length + 1}`,
              codename: `SPIDER-${String(boot.agents.length + 1).padStart(2, "0")}`,
              role: boot.settings.availableRoles?.[0] || "Specialist Agent",
              division:
                boot.settings.availableDivisions?.find((d) => d !== "Command") ||
                "Strategy",
              systemPrompt:
                "You are a specialist agent in the War Room. Contribute crisp, domain-focused reasoning.",
              color: "#22d3ee",
              avatarEmoji: "",
              avatarImage: null,
              isCommander: false,
              enabled: true,
              sortOrder: boot.agents.length + 1,
              museAccountId: null,
              fallbackProviderId: null,
              messageCount: 0,
              createdAt: "",
            });
            setManagerTab("agents");
            setManagerOpen(true);
          }}
          drawerOpen={drawerOpen}
          onOpenDrawer={() => setDrawerOpen(true)}
          onCloseDrawer={() => setDrawerOpen(false)}
          onRefreshQuotas={async () => {
            await api.refreshAllQuotas();
            await refreshBootstrap();
          }}
        />

        {drawerOpen && (
          <DiscussionDrawer
            rooms={boot.rooms}
            activeRoom={activeRoom}
            agents={boot.agents}
            messages={messages}
            notes={boot.notes}
            isRunning={roundInfo.running}
            isPaused={roundInfo.paused}
            currentRound={roundInfo.currentRound}
            maxRounds={roundInfo.maxRounds}
            isFullWidth={false}
            draftPrompt={draftPrompt}
            onDraftChange={setDraftPrompt}
            onSelectRoom={(id) => setActiveRoomId(id)}
            onCreateRoom={handleCreateRoom}
            onUpdateRoom={handleUpdateRoom}
            onClearMessages={handleClearMessages}
            onSendPrompt={handleSendPrompt}
            onControlRound={(action) =>
              activeRoom
                ? api.controlRoundtable(activeRoom.id, action)
                : Promise.resolve()
            }
            onIntervene={(note) =>
              activeRoom
                ? api.interveneRoundtable(activeRoom.id, note)
                : Promise.resolve()
            }
            onToggleReceipt={(messageId, emoji) =>
              activeRoom
                ? api.toggleMessageReceipt(activeRoom.id, messageId, emoji).then(() => {})
                : Promise.resolve()
            }
            onSaveNote={handleSaveNote}
            onDeleteNote={handleDeleteNote}
            onCollapse={() => setDrawerOpen(false)}
          />
        )}
      </main>

      <BottomTicker items={ticker} />

      <FleetManagerModal
        open={managerOpen}
        initialTab={managerTab}
        editingAgent={editingAgent}
        agents={boot.agents}
        accounts={boot.museAccounts}
        fallbacks={boot.fallbackProviders}
        settings={boot.settings}
        dbPath={boot.dbPath}
        onClose={() => {
          setManagerOpen(false);
          setEditingAgent(null);
        }}
        onRefresh={refreshBootstrap}
      />
    </div>
  );
}
