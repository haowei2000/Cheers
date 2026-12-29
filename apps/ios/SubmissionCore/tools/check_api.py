#!/usr/bin/env python3
"""Compile the actual Foundation-only iOS adapter and execute HTTP stub checks.

The existing TimeFormat declaration is read from Theme; no substitute production
models or API implementation are introduced. Xcode CI still builds the full app.
"""
from pathlib import Path
import platform
import subprocess
import tempfile

CORE = Path(__file__).resolve().parents[1]
IOS = CORE.parent
subprocess.run(["swift", "build", "--package-path", str(CORE)], check=True)
modules = []
for name in ["CheersContracts", "CheersSubmissionCore", "SwiftProtobuf"]:
    source = next(p for p in (CORE / ".build").rglob(name + ".swiftmodule") if p.is_file())
    modules += ["-I", str(source.parent)]
library = next((CORE / ".build").rglob("libCheersSubmissionCore.a"))
with tempfile.TemporaryDirectory(prefix="cheers-api-check-") as temp:
    temp = Path(temp)
    theme = (IOS / "Sources/UI/Foundations/Theme.swift").read_text()
    start = theme.index("enum TimeFormat {")
    # Copy the real declaration, balancing braces rather than relying on line numbers.
    cursor, depth = theme.index("{", start) + 1, 1
    while depth:
        depth += (theme[cursor] == "{") - (theme[cursor] == "}")
        cursor += 1
    helper = temp / "TimeFormat.swift"
    helper.write_text("import Foundation\n" + theme[start:cursor])
    files = [IOS / ("Sources/Models/" + name + ".swift") for name in ["DTOs", "Approval", "ToolPresentation", "MessageTree"]]
    files += [IOS / "Sources/Networking/APIClient.swift", helper, CORE / "APIChecks/main.swift"]
    executable = temp / "api-check"
    # SwiftProtobuf selects well-known JSON types through runtime protocol casts.
    # A plain archive argument may leave their extension/conformance objects out
    # of this hand-linked executable (notably Timestamp on Intel Darwin).
    # SwiftPM links those objects for its own executables; preserve them here too.
    subprocess.run(["swiftc", "-target", platform.machine() + "-apple-macosx13.0", *modules,
                    *map(str, files), "-Xlinker", "-force_load", "-Xlinker", str(library),
                    "-o", str(executable)], check=True)
    subprocess.run([str(executable)], check=True)
