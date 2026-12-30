import hashlib
import importlib.util
import io
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import MagicMock, patch
import zipfile


SOURCE = Path(__file__).resolve().parents[2] / "tools/native-test-postgres.py"
SPEC = importlib.util.spec_from_file_location("native_postgres", SOURCE)
native = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(native)


class NativePostgresTests(unittest.TestCase):
    def test_rejects_workstation_provisioning(self):
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaisesRegex(RuntimeError, "restricted"):
                native.runner_root()

    def test_checksum_failure_prevents_extraction(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "invalid.jar"
            archive.write_bytes(b"not the pinned binary")
            destination = root / "bin"
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                native.extract_verified(archive, destination, native.binary_spec("x86_64"))
            self.assertFalse(destination.exists())

    def test_verified_archive_preserves_executables_and_rejects_traversal(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("bin/postgres", "../escaped"):
                payload = io.BytesIO()
                with tarfile.open(fileobj=payload, mode="w:xz") as bundle:
                    member = tarfile.TarInfo(name)
                    member.size = 3
                    member.mode = 0o755
                    bundle.addfile(member, io.BytesIO(b"pg!"))
                archive = root / "fixture.jar"
                with zipfile.ZipFile(archive, "w") as jar:
                    jar.writestr("postgres-darwin-x86_64.txz", payload.getvalue())
                spec = dict(native.binary_spec("x86_64"), sha256=hashlib.sha256(archive.read_bytes()).hexdigest())
                if name.startswith(".."):
                    with self.assertRaises(tarfile.FilterError):
                        native.extract_verified(archive, root / "extracted", spec)
                    self.assertFalse((root / "escaped").exists())
                else:
                    native.extract_verified(archive, root / "extracted", spec)
                    binary = root / "extracted/bin/postgres"
                    self.assertEqual(binary.read_bytes(), b"pg!")
                    self.assertTrue(binary.stat().st_mode & 0o111)

    def test_native_archives_have_distinct_verified_members(self):
        intel = native.binary_spec("x86_64")
        arm = native.binary_spec("arm64")
        self.assertIn("darwin-amd64", intel["url"])
        self.assertIn("darwin-arm64v8", arm["url"])
        self.assertEqual(arm["member"], "postgres-darwin-arm_64.txz")
        self.assertNotEqual(intel["sha256"], arm["sha256"])
        self.assertEqual(len(arm["sha256"]), 64)

    def test_unsupported_architecture_does_not_download(self):
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(native.platform, "machine", return_value="unsupported"), \
                patch.object(native.urllib.request, "urlopen") as download:
            with self.assertRaisesRegex(RuntimeError, "Unsupported"):
                native.start(Path(directory))
            download.assert_not_called()

    def test_arm_archive_extracts_only_the_arm_payload(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            payload = io.BytesIO()
            with tarfile.open(fileobj=payload, mode="w:xz") as bundle:
                member = tarfile.TarInfo("bin/postgres")
                member.size = 3
                member.mode = 0o755
                bundle.addfile(member, io.BytesIO(b"arm"))
            archive = root / "arm.jar"
            with zipfile.ZipFile(archive, "w") as jar:
                jar.writestr("postgres-darwin-arm_64.txz", payload.getvalue())
            spec = dict(native.binary_spec("arm64"), sha256=hashlib.sha256(archive.read_bytes()).hexdigest())
            native.extract_verified(archive, root / "extracted", spec)
            self.assertEqual((root / "extracted/bin/postgres").read_bytes(), b"arm")

    def test_start_uses_private_data_loopback_and_bounded_commands(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            environment = root / "github-env"
            response = MagicMock()
            response.__enter__.return_value = io.BytesIO(b"download")
            available = MagicMock()
            available.__enter__.return_value.getsockname.return_value = ("127.0.0.1", 49152)
            with patch.dict(os.environ, {"GITHUB_ENV": str(environment)}), \
                    patch.object(native.urllib.request, "urlopen", return_value=response), \
                    patch.object(native, "extract_verified"), \
                    patch.object(native.socket, "socket", return_value=available), \
                    patch.object(native.subprocess, "check_output", return_value="postgres (PostgreSQL) 16.16\n"), \
                    patch.object(native.subprocess, "run") as run:
                native.start(root)
            initialize, start = run.call_args_list
            self.assertIn(str(root / "cheers-native-pg"), initialize.args[0])
            self.assertIn(f"-h 127.0.0.1 -p 49152 -k {root / 'cheers-native-pg'}", start.args[0])
            for call in run.call_args_list:
                self.assertTrue(call.kwargs["check"])
                self.assertLessEqual(call.kwargs["timeout"], 45)
            self.assertEqual(environment.read_text(), "DATABASE_URL=postgres://cheers_ci@127.0.0.1:49152/postgres\n")

    def test_stop_only_uses_own_cluster(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with patch.object(native.subprocess, "run") as run:
                native.stop(root)
                run.assert_not_called()
                data = root / "cheers-native-pg"
                data.mkdir()
                (data / "postmaster.pid").write_text("synthetic pid")
                native.stop(root)
                self.assertEqual(run.call_args.args[0][0], str(root / "cheers-native-postgres-bin/bin/pg_ctl"))
                self.assertIn(str(data), run.call_args.args[0])
                self.assertEqual(run.call_args.args[0][-1], "stop")


if __name__ == "__main__":
    unittest.main()
