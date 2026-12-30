"""Exercise build reuse invalidation with a real Git index and local packages."""

import argparse
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location("ci_product_tool", Path(__file__).resolve().parents[1] / "ci_tool.py")
tool = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = tool
SPEC.loader.exec_module(tool)


class ProductInputsTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.files = {
            "apps/ios/Cheers.xcodeproj/project.pbxproj":
                'isa = XCLocalSwiftPackageReference; relativePath = "../../packages/first";',
            "apps/ios/Sources/App.swift": "struct App {}",
            "apps/ios/Assets/Color.json": "{}",
            "apps/ios/Cheers.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved": "pins1",
            "packages/first/Package.swift": '.package (name: "Second", path: "../second")',
            "packages/first/Sources/View.swift": "struct View {}",
            "packages/second/Package.swift": "// no local dependencies",
            "packages/second/Resources/data.json": "{}",
            ".github/workflows/ci.yml": "build-for-testing",
            ".github/actions/ios-toolchain/action.yml": "Xcode_26.3.app",
            "scripts/ci_tool.py": "# builder controls",
            "VERSION": "1.0.0",
            "server/src/main.rs": "fn main() {}",
            "docs/help/README.md": "documentation",
        }
        for path, content in self.files.items():
            self.write(path, content)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        self.toolchain = dict(xcode="26.3 / build1", sdk="26.2", sdk_build="sdk1",
                              architecture="arm64", macos="os1", image="image1")

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)

    def key(self):
        return tool.ios_product_identity(self.root, self.toolchain)["key"]

    def test_discovers_transitive_local_swift_inputs(self):
        self.assertEqual(tool.swift_build_roots(self.root),
                         ("apps/ios", "packages/first", "packages/second"))

    def test_source_resource_lock_and_build_controls_invalidate_products(self):
        baseline = self.key()
        for path in self.files:
            if path.startswith(("server/", "docs/")):
                continue
            with self.subTest(path=path):
                self.write(path, self.files[path] + "\n// changed")
                self.assertNotEqual(self.key(), baseline)
                self.write(path, self.files[path])

    def test_gateway_and_docs_changes_preserve_product_key(self):
        baseline = self.key()
        self.write("server/src/main.rs", "// changed real Gateway")
        self.write("docs/help/README.md", "new docs")
        self.assertEqual(self.key(), baseline)

    def test_each_toolchain_dimension_invalidates_products(self):
        baseline = self.key()
        for field in self.toolchain:
            with self.subTest(field=field):
                original = self.toolchain[field]
                self.toolchain[field] += "-new"
                self.assertNotEqual(self.key(), baseline)
                self.toolchain[field] = original

    def test_added_and_deleted_build_files_invalidate_products(self):
        baseline = self.key()
        self.write("apps/ios/Sources/New.swift", "struct New {}")
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        added = self.key()
        self.assertNotEqual(added, baseline)
        subprocess.run(["git", "rm", "-q", "-f", "apps/ios/Sources/App.swift"], cwd=self.root, check=True)
        self.assertNotEqual(self.key(), added)

    def test_escaping_and_computed_package_paths_fail_closed(self):
        for manifest in ('.package(path: "../../../../outside")', '.package(path: packageRoot)'):
            with self.subTest(manifest=manifest):
                self.write("packages/first/Package.swift", manifest)
                with self.assertRaises(tool.CiToolError):
                    self.key()

    def test_product_metadata_mismatch_fails_verification(self):
        metadata = self.root / "products.json"
        metadata.write_text(json.dumps({"key": "wrong"}))
        args = argparse.Namespace(verify=metadata, output=None, github_output=None)
        with mock.patch.object(tool, "REPO_ROOT", self.root), \
             mock.patch.object(tool.subprocess, "run", return_value=mock.Mock(stdout="pinned")), \
             mock.patch.object(tool, "ios_product_identity", return_value={"key": "expected"}), \
             mock.patch.dict(tool.os.environ, {"ImageVersion": "image1"}):
            with self.assertRaisesRegex(tool.CiToolError, "do not match"):
                tool.command_ios_products_key(args)

    def test_exact_metadata_verifies_without_claiming_test_results(self):
        result = tool.ios_product_identity(self.root, self.toolchain)
        metadata = self.root / "products.json"
        metadata.write_text(json.dumps(result))
        args = argparse.Namespace(verify=metadata, output=None, github_output=None)
        with mock.patch.object(tool.subprocess, "run", return_value=mock.Mock(stdout="pinned")), \
             mock.patch.object(tool, "ios_product_identity", return_value=result), \
             mock.patch.dict(tool.os.environ, {"ImageVersion": "image1"}):
            self.assertEqual(tool.command_ios_products_key(args), 0)
        self.assertNotIn("test_results", result)


if __name__ == "__main__":
    unittest.main()
