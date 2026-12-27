import { PairingState } from "@/api/hosts";
import { createRoot } from "react-dom/client";
import { Dialog } from "@/components/ui/dialog";
import { Stepper } from "@/components/ui/stepper";
import { ThemeProvider } from "@/components/ui/theme";
import { queryClient } from "@/lib/queryClient";
import type { HostPairing } from "@/api/bots";
import { PairingInstructions } from "./PairingInstructions";
import "@/index.css";

const pairing: HostPairing = {
  pairing_code: "preview_pairing_code",
  pairing_id: "preview",
  bot_id: "bot-preview",
  host_id: "host-preview",
  device_name: "Local Mac",
  agent_type: "codex",
  status: PairingState.Pending,
  expires_at: "2099-01-01T00:00:00Z",
  ttl_secs: 900,
  redeem_path: "/hosts/redeem",
  control_url: "wss://cheers.example.com",
  reachability: { configured: true, public_base: "https://cheers.example.com" },
  live_pairings: 1,
};

queryClient.setQueryData(["hosts", "guidance"], {
  pairing_code_placeholder: "{{code}}",
  prompt_template: "Connect the Cheers bot on this computer using {{code}}.\n\nInstall the connector, pair this device, and report when it is online.",
});

createRoot(document.getElementById("root")!).render(
  <ThemeProvider>
    <Dialog title="Connect a device" onClose={() => {}} maxWidth="max-w-2xl">
      <div className="space-y-4">
        <Stepper currentStep={1} steps={["Bot & agent", "Install & connect"]} />
        <p className="text-regular font-medium">Preview Bot (@preview_bot)</p>
        <p role="status" className="text-regular text-content-secondary">Waiting for this device to pair…</p>
        <PairingInstructions pairing={pairing} agent="codex" secondsLeft={881} />
      </div>
    </Dialog>
  </ThemeProvider>,
);
