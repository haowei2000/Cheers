import { FileIcon, defaultStyles, type DefaultExtensionType, type FileIconProps } from "react-file-icon";
import { Folder } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";

export function fileExtensionOf(name: string): string {
  const base = name.split("/").pop() ?? name;
  return base.includes(".") ? base.split(".").pop()!.toLowerCase() : "";
}

const EXTENSION_STYLE_ALIASES: Record<string, Partial<FileIconProps>> = {
  yaml: defaultStyles.yml ?? { type: "code" },
  toml: { type: "settings" },
  env: { type: "settings" },
  conf: { type: "settings" },
  tsx: defaultStyles.ts ?? { type: "code" },
  jsx: defaultStyles.js ?? { type: "code" },
  mjs: defaultStyles.js ?? { type: "code" },
  cjs: defaultStyles.js ?? { type: "code" },
  rs: { type: "code" },
  go: { type: "code" },
  sh: { type: "code" },
  zsh: { type: "code" },
  sql: { type: "code" },
  lock: { type: "settings" },
};

/**
 * Unified UI-layer file and folder icon backed by `react-file-icon` (Seti palette)
 * for files and `lucide-react` `Folder` for directories.
 */
export function FileGlyph({
  name,
  isDir = false,
  size = 16,
  className,
}: {
  name: string;
  isDir?: boolean;
  size?: number;
  className?: string;
}) {
  if (isDir) {
    return (
      <Folder
        className={cn("shrink-0 text-info-400", className)}
        style={{ width: size, height: size }}
        aria-hidden="true"
      />
    );
  }
  const ext = fileExtensionOf(name);
  const style = defaultStyles[ext as DefaultExtensionType] ?? EXTENSION_STYLE_ALIASES[ext] ?? {};
  return (
    <span
      className={cn("inline-block shrink-0 leading-none", className)}
      style={{ width: size }}
      aria-hidden="true"
    >
      <FileIcon extension={ext || undefined} {...style} />
    </span>
  );
}
