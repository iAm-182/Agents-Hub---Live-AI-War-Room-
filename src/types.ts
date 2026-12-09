export interface QuotaDetail {
  planLabel: string;
  planValue: string;
  planSubtext?: string | null;
  planUsedPercent?: number | null;
  extraLabel?: string | null;
  extraValue?: string | null;
  extraSubtext?: string | null;
  extraUsedPercent?: number | null;
}

export interface Agent {
  id: string;
  name: string;
  codename: string;
  role: string;
  division: string;
  systemPrompt: string;
  color: string;
  avatarEmoji: string;
  avatarImage?: string | null;
  isCommander: boolean;
  enabled: boolean;
  sortOrder: number;
  museAccountId?: string | null;
  fallbackProviderId?: string | null;
  messageCount: number;
  createdAt: string;
}

export interface MuseAccountView {
  id: string;
  label: string;
  email?: string | null;
  hasCookie: boolean;
  proxyUrl?: string | null;
  authStatus: "unknown" | "authenticated" | "expired" | "error" | string;
  quotaText?: string | null;
  quotaPercent?: number | null;
  quotaDetail?: QuotaDetail | null;
  lastCheckedAt?: string | null;
  lastError?: string | null;
}

export interface FallbackProviderView {
  id: string;
  name: string;
  kind: "openai_compatible" | "gemini" | string;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  isDefault: boolean;
  enabled: boolean;
}

export interface Room {
  id: string;
  name: string;
  topic: string;
  mode: "roundtable" | "parallel" | "debate" | "relay" | string;
  commanderAgentId?: string | null;
  maxRounds: number;
  sharedContext: string;
  createdAt: string;
  updatedAt: string;
}

export interface ChatMessage {
  id: string;
  roomId: string;
  senderType: "user" | "agent" | "system" | string;
  agentId?: string | null;
  agentName?: string | null;
  agentRole?: string | null;
  agentColor?: string | null;
  content: string;
  providerUsed?: string | null;
  roundNum: number;
  mode?: string | null;
  latencyMs?: number | null;
  receipts?: string[];
  createdAt: string;
}

export interface SharedNote {
  id: string;
  roomId?: string | null;
  title: string;
  content: string;
  tags: string;
  pinned: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface AppSettings {
  teamName: string;
  ownerName: string;
  ownerTitle: string;
  ownerAvatarImage?: string | null;
  availableRoles: string[];
  availableDivisions: string[];
  maxConcurrency: number;
  staggerMs: number;
  autoFallback: boolean;
  autoApproveSafeTools: boolean;
  sandboxMode: boolean;
  injectSharedNotes: boolean;
}

export interface BootstrapState {
  agents: Agent[];
  museAccounts: MuseAccountView[];
  fallbackProviders: FallbackProviderView[];
  rooms: Room[];
  notes: SharedNote[];
  settings: AppSettings;
  dbPath: string;
}

export interface AccountTestResult {
  account: MuseAccountView;
  ok: boolean;
  message: string;
}

export type WarRoomEvent =
  | {
      type: "signal_pulse";
      id: string;
      from_id: string;
      to_id: string;
      label: string;
      color: string;
    }
  | {
      type: "broadcast_burst";
      id: string;
      source_id: string;
      label: string;
      color: string;
    }
  | {
      type: "agent_state";
      agent_id: string;
      state: "idle" | "thinking" | "speaking" | "fallback" | "error" | string;
      bubble?: string | null;
      provider_used?: string | null;
    }
  | {
      type: "message_created";
      message: ChatMessage;
    }
  | {
      type: "message_delta";
      message_id: string;
      room_id: string;
      agent_id: string;
      content: string;
    }
  | {
      type: "message_completed";
      message_id: string;
      room_id: string;
      agent_id: string;
      content: string;
      provider_used: string;
      latency_ms: number;
      receipts: string[];
    }
  | {
      type: "message_receipt_updated";
      message_id: string;
      room_id: string;
      receipts: string[];
    }
  | {
      type: "ticker_log";
      id: string;
      timestamp: string;
      text: string;
      kind: string;
    }
  | {
      type: "round_state";
      room_id: string;
      running: boolean;
      paused: boolean;
      current_round: number;
      max_rounds: number;
      mode: string;
    };

export interface LiveAgentStatus {
  state: "idle" | "thinking" | "speaking" | "fallback" | "error";
  bubble?: string;
  providerUsed?: string;
  updatedAt: number;
}

export interface ActivePulse {
  id: string;
  fromId: string;
  toId: string;
  label: string;
  color: string;
  createdAt: number;
}

export interface ActiveBurst {
  id: string;
  sourceId: string;
  label: string;
  color: string;
  createdAt: number;
}

export interface TickerItem {
  id: string;
  timestamp: string;
  text: string;
  kind: string;
}

export interface FireStrikeEvent {
  id: string;
  targetIds: string[];
  phase: "launch" | "impact" | "cascade";
  startedAt: number;
}
