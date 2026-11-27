import { FileGlyph } from "@/components/ui/file-icon";

export function FsTreeIcon({
  isDir,
  name,
  size = 16,
}: {
  isDir: boolean;
  name: string;
  size?: number;
}) {
  return <FileGlyph isDir={isDir} name={name} size={size} />;
}
