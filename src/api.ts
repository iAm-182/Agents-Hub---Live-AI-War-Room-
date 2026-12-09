import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AccountTestResult,
  Agent,
  AppSettings,
  BootstrapState,
  ChatMessage,
  FallbackProviderView,
  MuseAccountView,
  Room,
  SharedNote,
  WarRoomEvent,
} from "./types";

export const api = {
  getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),

  saveAgent: (agent: Agent) => invoke<Agent>("save_agent", { agent }),
  deleteAgent: (agentId: string) => invoke<void>("delete_agent", { agentId }),
  reorderAgents: (orderedIds: string[]) =>
    invoke<Agent[]>("reorder_agents", { orderedIds }),

  saveMuseAccount: (payload: {
    id?: string | null;
    label: string;
    rawCookie?: string | null;
    proxyUrl?: string | null;
  }) => invoke<MuseAccountView>("save_muse_account", { payload }),

  deleteMuseAccount: (accountId: string) =>
    invoke<void>("delete_muse_account", { accountId }),

  testMuseAccount: (accountId: string) =>
    invoke<AccountTestResult>("test_muse_account", { accountId }),

  refreshAllQuotas: () => invoke<MuseAccountView[]>("refresh_all_quotas"),

  saveFallbackProvider: (payload: {
    id?: string | null;
    name: string;
    kind: string;
    baseUrl: string;
    model: string;
    apiKey?: string | null;
    isDefault: boolean;
    enabled: boolean;
  }) => invoke<FallbackProviderView>("save_fallback_provider", { payload }),

  deleteFallbackProvider: (id: string) =>
    invoke<void>("delete_fallback_provider", { id }),

  saveRoom: (room: Room) => invoke<Room>("save_room", { room }),
  deleteRoom: (roomId: string) => invoke<void>("delete_room", { roomId }),

  getRoomMessages: (roomId: string, limit = 150) =>
    invoke<ChatMessage[]>("get_room_messages", { roomId, limit }),

  clearRoomMessages: (roomId: string) =>
    invoke<void>("clear_room_messages", { roomId }),

  startDiscussion: (payload: {
    roomId: string;
    prompt: string;
    mode?: string;
    targetAgentIds?: string[];
    maxRounds?: number;
  }) => invoke<void>("start_discussion", { payload }),

  controlRoundtable: (roomId: string, action: "pause" | "resume" | "stop") =>
    invoke<void>("control_roundtable", { roomId, action }),

  interveneRoundtable: (roomId: string, note: string) =>
    invoke<void>("intervene_roundtable", { roomId, note }),

  toggleMessageReceipt: (roomId: string, messageId: string, emoji: string) =>
    invoke<string[]>("toggle_message_receipt", { roomId, messageId, emoji }),

  saveSharedNote: (note: SharedNote) =>
    invoke<SharedNote>("save_shared_note", { note }),

  deleteSharedNote: (id: string) => invoke<void>("delete_shared_note", { id }),

  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),

  onWarRoomEvent: (handler: (ev: WarRoomEvent) => void): Promise<UnlistenFn> =>
    listen<WarRoomEvent>("warroom:event", (event) => handler(event.payload)),
};
