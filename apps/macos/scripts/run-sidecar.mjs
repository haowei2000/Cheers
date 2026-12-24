import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(fileURLToPath(import.meta.url));
const isWin = process.platform === "win32";
const script = path.join(root, isWin ? "build-sidecar.ps1" : "build-sidecar.sh");

const result = isWin
  ? spawnSync(
      "powershell",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script],
      { stdio: "inherit" }
    )
  : spawnSync("bash", [script], { stdio: "inherit" });

process.exit(result.status ?? 1);
