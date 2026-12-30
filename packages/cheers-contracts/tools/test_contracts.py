"""Exercise the compatibility gate with real schema changes."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parents[1]
BUF = PACKAGE / "node_modules/.bin/buf"


class BreakingGateTests(unittest.TestCase):
    def compare(self, change, version="v1"):
        with tempfile.TemporaryDirectory(prefix="cheers-breaking-") as temp:
            path = Path(temp)
            shutil.copytree(ROOT / "server/proto", path / "proto")
            shutil.copytree(PACKAGE / "proto/cheers/testing", path / "proto/cheers/testing")
            source = path / f"proto/cheers/chat/{version}/{'messages' if version == 'v1' else 'submissions'}.proto"
            source.write_text(change(source.read_text()))
            (path / "buf.yaml").write_text(json.dumps({
                "version": "v2", "modules": [{"path": "proto"}],
                "breaking": {"use": ["FILE"]},
            }))
            return subprocess.run(
                [str(BUF), "breaking", "--against", str(PACKAGE / f"compatibility/initial-{version}.binpb")],
                cwd=path, text=True, capture_output=True,
                env=dict(os.environ, BUF_CACHE_DIR=str(PACKAGE / ".cache/buf")),
            )

    def test_workspace_images_pass_retained_baseline(self):
        result = subprocess.run(
            ["python3", str(PACKAGE / "tools/contracts.py"), "breaking", str(PACKAGE / "compatibility/initial-v1.binpb")],
            cwd=ROOT, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_v2_json_name_change_is_rejected(self):
        result = self.compare(lambda source: source.replace('json_name = "context_prompt"', 'json_name = "prompt"'), version="v2")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("json_name", result.stdout + result.stderr)

    def test_existing_schema_passes(self):
        result = self.compare(lambda source: source)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_json_name_change_is_rejected(self):
        result = self.compare(lambda source: source.replace('json_name = "session_id"', 'json_name = "session_target"'))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("json_name", result.stdout + result.stderr)

    def test_optional_addition_is_accepted(self):
        result = self.compare(lambda source: source.replace("\n}\n", '\n  optional string future_field = 100;\n}\n'))
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
