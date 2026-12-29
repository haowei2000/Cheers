#!/usr/bin/env python3
"""Pinned, binary-only PostgreSQL 16 for an isolated GitHub macOS runner.

This never starts a workstation database or invokes a package manager.
The Zonky archive bundles its libraries; changing it requires updating the hash.
"""
import hashlib
import os
from pathlib import Path
import platform
import shutil
import socket
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

VERSION = "16.16.0"
ARCHIVES = {
    "x86_64": {
        "artifact": "darwin-amd64",
        "member": "postgres-darwin-x86_64.txz",
        "sha256": "551a49cfc9997905b271bc49e06e5e55f2874e1606d8ff88993700520addab30",
    },
    "arm64": {
        "artifact": "darwin-arm64v8",
        "member": "postgres-darwin-arm_64.txz",
        "sha256": "f8c8cbd962a25a15e918fe094813a9ad48e6c99e0c9e93a1cf98b986cb840dd7",
    },
}


def binary_spec(machine):
    if machine not in ARCHIVES:
        raise RuntimeError(f"Unsupported native PostgreSQL architecture: {machine}")
    spec = dict(ARCHIVES[machine])
    artifact = spec["artifact"]
    spec["url"] = (
        "https://repo.maven.apache.org/maven2/io/zonky/test/postgres/"
        f"embedded-postgres-binaries-{artifact}/{VERSION}/"
        f"embedded-postgres-binaries-{artifact}-{VERSION}.jar"
    )
    return spec


def runner_root():
    if os.environ.get("GITHUB_ACTIONS") != "true" or platform.system() != "Darwin":
        raise RuntimeError("Native PostgreSQL provisioning is restricted to GitHub macOS CI")
    return Path(os.environ["RUNNER_TEMP"]).resolve()


def extract_verified(archive, destination, spec):
    with archive.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    if digest != spec["sha256"]:
        raise ValueError("PostgreSQL binary archive SHA-256 mismatch")
    with zipfile.ZipFile(archive) as jar, jar.open(spec["member"]) as payload:
        with tarfile.open(fileobj=payload, mode="r|xz") as bundle:
            bundle.extractall(destination, filter="data")


def start(root):
    machine = platform.machine()
    spec = binary_spec(machine)
    binaries = root / "cheers-native-postgres-bin"
    archive = root / f"cheers-postgres-{machine}-{VERSION}.jar"
    print(f"Downloading pinned PostgreSQL {VERSION} binary archive for {machine}", flush=True)
    with urllib.request.urlopen(spec["url"], timeout=30) as response, archive.open("wb") as target:
        shutil.copyfileobj(response, target)
    print("Verifying SHA-256 and extracting bundled libraries", flush=True)
    extract_verified(archive, binaries, spec)
    bindir = binaries / "bin"
    version = subprocess.check_output([str(bindir / "postgres"), "--version"], text=True, timeout=10).strip()
    if version != "postgres (PostgreSQL) 16.16":
        raise RuntimeError(f"Unexpected PostgreSQL version: {version}")
    print(version, flush=True)
    data = root / "cheers-native-pg"
    print("Initializing private CI database cluster", flush=True)
    subprocess.run([str(bindir / "initdb"), "-D", str(data), "-U", "cheers_ci", "-A", "trust", "--encoding=UTF8", "--locale=C"], check=True, timeout=45)
    with socket.socket() as available:
        available.bind(("127.0.0.1", 0))
        port = available.getsockname()[1]
    print("Starting PostgreSQL on an isolated loopback port", flush=True)
    subprocess.run([str(bindir / "pg_ctl"), "-D", str(data), "-l", str(root / "cheers-native-pg.log"), "-o", f"-h 127.0.0.1 -p {port} -k {data}", "-w", "-t", "30", "start"], check=True, timeout=40)
    with Path(os.environ["GITHUB_ENV"]).open("a") as output:
        output.write(f"DATABASE_URL=postgres://cheers_ci@127.0.0.1:{port}/postgres\n")


def stop(root):
    data = root / "cheers-native-pg"
    if (data / "postmaster.pid").exists():
        subprocess.run([str(root / "cheers-native-postgres-bin/bin/pg_ctl"), "-D", str(data), "-m", "fast", "-w", "-t", "30", "stop"], check=True, timeout=40)


if __name__ == "__main__":
    if sys.argv[1:] not in (["start"], ["stop"]):
        raise SystemExit("usage: native-test-postgres.py start|stop")
    {"start": start, "stop": stop}[sys.argv[1]](runner_root())
