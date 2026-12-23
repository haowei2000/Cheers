import { useState } from "react";
import { createRoot } from "react-dom/client";
import { HostSessionPicker, type PickedHostSession } from "./HostSessionPicker";
import "@/index.css";

function Preview() {
  const [picked, setPicked] = useState<PickedHostSession | null>(null);
  const [open, setOpen] = useState(true);
  return <main className="min-h-screen bg-canvas p-4">
    {open && <HostSessionPicker mode="attach" onClose={() => setOpen(false)}
      onSelect={async (selection) => { setPicked(selection); }} />}
    {picked && <output aria-label="Selected session">{picked.session.session_id}</output>}
  </main>;
}

createRoot(document.getElementById("root")!).render(<Preview />);
