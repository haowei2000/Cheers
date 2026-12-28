import { useState } from "react";
import { createRoot } from "react-dom/client";
import { SessionChip } from "@/features/chat/SessionChip";
import { panelsFor } from "@/features/chat/panels/registry";
import "@/features/chat/workbench/panels/SessionsPanel";
import type { SendResourceReq } from "@/features/chat/workbench/fsClient";
import "@/index.css";

const panel = panelsFor("lane").find(p => p.id === "sessions")!;
const bots = [{ botId: "shared", name: "Shared bot" }];
const read: SendResourceReq = async (verb, params) => {
  const response = await fetch(`/fixture/${verb}/${params.channel_id}`);
  if (!response.ok) throw new Error("Disconnected");
  return response.json();
};

function Preview() {
  const [channelId, setChannel] = useState("alpha");
  const [target, setTarget] = useState("");
  return (
    <main className="p-4">
      <button onClick={() => { setChannel("beta"); setTarget(""); }}>Switch to beta</button>
      <section aria-label="Session picker">
        <SessionChip channelId={channelId} bots={bots} value={target} onChange={setTarget}
          sendResourceReq={read} onManageSessions={() => {}} />
      </section>
      <section aria-label="Session management">
        {panel.render({ channelId, sendResourceReq: read })}
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Preview />);
