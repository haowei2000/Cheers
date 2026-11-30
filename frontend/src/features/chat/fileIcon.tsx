import { FileGlyph } from "@/components/ui/file-icon";
import type { FileInfo } from "@/types";

export function FileTypeIcon({
  file,
  size = 28,
  className = "",
}: {
  file: FileInfo;
  size?: number;
  className?: string;
}) {
  return (
    <FileGlyph
      name={file.original_filename || file.file_id}
      size={size}
      className={className}
    />
  );
}
