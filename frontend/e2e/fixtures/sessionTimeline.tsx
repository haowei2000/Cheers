import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import "../../src/index.css";
import { ChannelView } from "../../src/features/chat/ChannelView";
import { useAuthStore } from "../../src/stores/authStore";
import { ControlSizeProvider } from "../../src/components/ui/control-size";

useAuthStore.getState().setAuth({ user_id: "viewer", username: "viewer", display_name: "Viewer", role: "member" }, "fixture");
createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={new QueryClient()}>
    <ControlSizeProvider size="regular">
      <main className="flex h-screen">
        <ChannelView channel={{ channel_id: "channel", type: "private", name: "Recovery" }} />
      </main>
    </ControlSizeProvider>
  </QueryClientProvider>,
);
