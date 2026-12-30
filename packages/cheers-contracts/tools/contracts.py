#!/usr/bin/env python3
"""Reproduce checked-in transport types and run their shared fixtures."""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import tempfile
import urllib.request
import zipfile

PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parents[1]
TOOLS = json.loads((PACKAGE / "tooling.json").read_text())
BUF = PACKAGE / "node_modules/.bin/buf"


def run(*args, cwd=ROOT, env=None):
    environment = dict(os.environ, BUF_CACHE_DIR=str(PACKAGE / ".cache/buf"))
    if env:
        environment.update(env)
    subprocess.run([str(x) for x in args], cwd=cwd, env=environment, check=True)


def verify_tools():
    version = subprocess.check_output([BUF, "--version"], text=True).strip()
    if version != TOOLS["buf"]:
        raise SystemExit("Run npm ci in packages/cheers-contracts to install pinned tools")
    protoc = PACKAGE / ".cache/protoc/bin/protoc"
    version = subprocess.check_output([protoc, "--version"], text=True).strip()
    if version != "libprotoc " + TOOLS["protoc"]:
        raise SystemExit("Install protoc " + TOOLS["protoc"] + " in .cache/protoc")
    swift = PACKAGE / ".cache/bin/protoc-gen-swift"
    version = subprocess.check_output([swift, "--version"], text=True).strip()
    if version != "protoc-gen-swift " + TOOLS["swiftProtobuf"]:
        raise SystemExit("Run prepare-swift to build the pinned Swift generator")


def prepare_swift():
    run("swift", "package", "--package-path", PACKAGE, "resolve")
    checkout = PACKAGE / ".build/checkouts/swift-protobuf"
    run("swift", "build", "--package-path", checkout, "-c", "release", "--product", "protoc-gen-swift")
    bindir = subprocess.check_output(
        ["swift", "build", "--package-path", str(checkout), "-c", "release", "--show-bin-path"], text=True
    ).strip()
    destination = PACKAGE / ".cache/bin/protoc-gen-swift"
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(Path(bindir) / "protoc-gen-swift", destination)


def prepare_protoc():
    system = {"Darwin": "osx", "Linux": "linux"}.get(platform.system())
    arch = {"arm64": "aarch_64", "aarch64": "aarch_64", "x86_64": "x86_64"}.get(platform.machine())
    archive = f"protoc-{TOOLS['protoc']}-{system}-{arch}.zip"
    expected = TOOLS["protocArchives"].get(archive)
    if not expected:
        raise SystemExit("No pinned protoc archive for this platform")
    cache = PACKAGE / ".cache"
    cache.mkdir(exist_ok=True)
    target = cache / archive
    if not target.exists():
        url = f"https://github.com/protocolbuffers/protobuf/releases/download/v{TOOLS['protoc']}/{archive}"
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != expected:
            raise SystemExit("protoc checksum mismatch")
        target.write_bytes(data)
    if hashlib.sha256(target.read_bytes()).hexdigest() != expected:
        raise SystemExit("cached protoc checksum mismatch")
    with zipfile.ZipFile(target) as source:
        source.extractall(cache / "protoc")
    (cache / "protoc/bin/protoc").chmod(0o755)


def generate(destination):
    verify_tools()
    run(BUF, "lint")
    config = json.loads((ROOT / "buf.gen.yaml").read_text())
    for plugin in config["plugins"]:
        language = Path(plugin["out"]).name
        plugin["out"] = str(destination / language)
    with tempfile.TemporaryDirectory(prefix="cheers-proto-") as temp:
        descriptor = Path(temp) / "contracts.binpb"
        run(BUF, "build", "-o", descriptor)
        run(BUF, "generate", "--template", json.dumps(config))
        run("cargo", "run", "--locked", "--manifest-path", PACKAGE / "Cargo.toml",
            "--features", "codegen", "--bin", "generate-rust", "--",
            descriptor, destination / "rust")


def snapshot(directory):
    return {str(p.relative_to(directory)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in directory.rglob("*") if p.is_file()}


def check():
    with tempfile.TemporaryDirectory(prefix="cheers-generated-") as temp:
        destination = Path(temp)
        generate(destination)
        expected, actual = snapshot(PACKAGE / "generated"), snapshot(destination)
        different = sorted(p for p in expected.keys() | actual.keys() if expected.get(p) != actual.get(p))
        if different:
            raise SystemExit("Generated files differ. Run npm run generate.\n" + "\n".join(different))
        print("Generated files match pinned tools, including additions and deletions.")


def test(language):
    if language == "rust":
        run("cargo", "test", "--locked", "--manifest-path", PACKAGE / "Cargo.toml")
    elif language == "typescript":
        run("npm", "run", "typecheck", cwd=PACKAGE)
        run("npm", "test", cwd=PACKAGE)
    elif language == "swift":
        env = dict(os.environ, CHEERS_CONTRACT_FIXTURES=str(PACKAGE / "fixtures/protojson.json"))
        run("swift", "run", "--package-path", PACKAGE, "ContractFixtures", env=env)
    elif language == "kotlin":
        run("gradle", "--no-daemon", "test", cwd=PACKAGE / "kotlin")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["prepare-protoc", "prepare-swift", "generate", "check", "test", "breaking"])
    parser.add_argument("argument", nargs="?")
    args = parser.parse_args()
    if args.command == "prepare-protoc":
        prepare_protoc()
    elif args.command == "prepare-swift":
        prepare_swift()
    elif args.command == "generate":
        # Stage a complete replacement so deleted .proto files leave no stale output.
        with tempfile.TemporaryDirectory(prefix="cheers-generated-") as temp:
            generate(Path(temp))
            dest = PACKAGE / "generated"
            if dest.exists():
                shutil.rmtree(dest)
            shutil.copytree(temp, dest)
    elif args.command == "check":
        check()
    elif args.command == "breaking":
        if not args.argument:
            parser.error("breaking requires a Git ref or a retained Buf descriptor")
        # Compare complete images. With multiple local modules, comparing the
        # workspace directly to one retained image compares each module against
        # the whole baseline and falsely reports the other module's files deleted.
        with tempfile.TemporaryDirectory(prefix="cheers-compatibility-") as temp:
            current = Path(temp) / "current.binpb"
            previous = Path(temp) / "previous.binpb"
            run(BUF, "build", "-o", current)
            run(BUF, "build", args.argument, "-o", previous)
            run(BUF, "breaking", current, "--against", previous)
    elif args.command == "test":
        if args.argument not in ("rust", "typescript", "swift", "kotlin"):
            parser.error("test requires rust, typescript, swift or kotlin")
        test(args.argument)


if __name__ == "__main__":
    main()
