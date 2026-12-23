import { useState } from "react";
import { createRoot } from "react-dom/client";
import { Toaster } from "react-hot-toast";
import { useChatStore } from "@/stores/chatStore";
import { NewChannelDialog } from "./NewChannelDialog";
import "@/index.css";

function Preview() {
  const [open, setOpen] = useState(true);
  const selectedChannelId = useChatStore((state) => state.selectedChannelId);
  return <main className="min-h-screen bg-canvas p-4">
    <Toaster />
    {open && <NewChannelDialog workspaceId="workspace-1" onClose={() => setOpen(false)} />}
    {selectedChannelId && <output aria-label="Selected channel">{selectedChannelId}</output>}
  </main>;
}

createRoot(document.getElementById("root")!).render(<Preview />);
