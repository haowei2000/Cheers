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
                native.extract_verified(archive, destination)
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
                with patch.object(native, "SHA256", hashlib.sha256(archive.read_bytes()).hexdigest()):
                    if name.startswith(".."):
                        with self.assertRaises(tarfile.FilterError):
                            native.extract_verified(archive, root / "extracted")
                        self.assertFalse((root / "escaped").exists())
                    else:
                        native.extract_verified(archive, root / "extracted")
                        binary = root / "extracted/bin/postgres"
                        self.assertEqual(binary.read_bytes(), b"pg!")
                        self.assertTrue(binary.stat().st_mode & 0o111)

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
