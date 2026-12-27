import { createRoot } from "react-dom/client";
import { PermissionCard } from "@/features/chat/PermissionCard";
import type { Message } from "@/types";
import "@/index.css";

const mcp = new URLSearchParams(location.search).has("mcp");
const message: Message = {
  msg_id: "card",
  sender_type: "bot",
  sender_id: "bot",
  msg_type: "permission",
  content: "Review access",
  content_data: {
    kind: mcp ? "mcp_approval" : "agent_bridge_permission_request",
    request_id: "approval",
    bot_owner_id: "owner",
    approver_user_id: mcp ? "requester" : undefined,
    title: "Read the workspace?",
    options: [{ optionId: "opaque", kind: "allow_once", name: "Allow once" }],
  },
};

createRoot(document.getElementById("root")!).render(
  <main className="p-4">
    <PermissionCard message={message} channelId="channel" currentUserId={mcp ? "requester" : "owner"} />
  </main>,
);
