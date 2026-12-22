import { isCanvasPath } from "../workbench/sceneState";

/** A canvas with nothing on it yet. `canvas: 1` is what makes the Workbench offer the
 *  canvas view; the empty lists give an agent or a person somewhere to add to. */
export const EMPTY_CANVAS = "canvas: 1\nnodes: []\nedges: []\n";

/** Where a canvas named in the library lands. A bare name goes in `canvases/` and gets
 *  the canvas suffix; a name that already has a folder or the suffix is kept as typed,
 *  so the field never fights someone who knows the path they want. */
export function canvasPathFor(name: string): string | null {
  const trimmed = name.trim().replace(/^\/+/, "");
  if (!trimmed || trimmed.endsWith("/")) return null;
  const file = isCanvasPath(trimmed) ? trimmed : `${trimmed}.canvas.yaml`;
  return file.includes("/") ? file : `canvases/${file}`;
}

export interface NewArtifactSpec {
  path: string;
  isCanvas: boolean;
  initialContent: string;
}

const HAS_EXTENSION = /\/?[^/]+\.[a-zA-Z0-9_-]+$/;

/** Resolve a name typed in the Artifacts `+` field:
 *  - Explicit canvas suffix (`.canvas.yaml`/`.yml`/`.json`) -> empty canvas.
 *  - Any other explicit file extension (e.g. `test.md`) -> empty plain file.
 *  - Bare name with no extension (e.g. `roadmap`) -> canvas under `canvases/`. */
export function artifactPathFor(name: string, currentFolder = ""): NewArtifactSpec | null {
  const trimmed = name.trim().replace(/^\/+/, "");
  if (!trimmed || trimmed.endsWith("/")) return null;

  if (isCanvasPath(trimmed)) {
    return {
      path: trimmed.includes("/") ? trimmed : `canvases/${trimmed}`,
      isCanvas: true,
      initialContent: EMPTY_CANVAS,
    };
  }

  if (HAS_EXTENSION.test(trimmed)) {
    const folder = currentFolder.trim().replace(/^\/+|\/+$/g, "");
    const path = !trimmed.includes("/") && folder ? `${folder}/${trimmed}` : trimmed;
    return { path, isCanvas: false, initialContent: "" };
  }

  const canvasPath = canvasPathFor(trimmed);
  return canvasPath ? { path: canvasPath, isCanvas: true, initialContent: EMPTY_CANVAS } : null;
}

const TEXT_UPLOAD_EXTENSIONS = new Set([
  "md", "markdown", "mdx", "txt", "json", "yaml", "yml", "toml", "csv", "tsv",
  "xml", "svg", "html", "htm", "css", "scss", "js", "jsx", "mjs", "cjs",
  "ts", "tsx", "mts", "cts", "rs", "py", "go", "sh", "bash", "zsh", "sql",
  "env", "ini", "cfg", "conf", "log", "gitignore", "dockerfile",
]);

export function isTextUploadFile(file: { name: string; type: string }): boolean {
  if (file.type.startsWith("text/")) return true;
  if (file.type === "application/json" || file.type === "application/xml" || file.type === "application/yaml") return true;
  const base = file.name.trim().toLowerCase();
  const dot = base.lastIndexOf(".");
  if (dot <= 0) return false;
  return TEXT_UPLOAD_EXTENSIONS.has(base.slice(dot + 1));
}
