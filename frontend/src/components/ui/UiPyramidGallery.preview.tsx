import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { ThemeProvider } from "@/components/ui/theme";
import { TitleTooltip } from "@/components/ui/title-tooltip";
import { UiPyramidGallery } from "@/components/ui/UiPyramidGallery";
import "@/index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      <MemoryRouter>
        <UiPyramidGallery />
        <TitleTooltip />
      </MemoryRouter>
    </ThemeProvider>
  </StrictMode>,
);
