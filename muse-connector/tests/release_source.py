"""Offline regression for the release resolver. All refs belong to a temporary repo."""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

RESOLVER = Path(__file__).resolve().parents[1] / "scripts" / "resolve-release-source.ps1"


class ReleaseSourceTest(unittest.TestCase):
    def test_tag_identity_and_version_gates(self):
        with tempfile.TemporaryDirectory(prefix="muselink-release-") as fixture:
            root = Path(fixture)

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

            def resolve(tag, *args, expect_ok=True):
                result = subprocess.run(
                    ["pwsh", "-NoProfile", "-File", str(RESOLVER), "-Tag", tag, *args],
                    cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace",
                )
                self.assertEqual(result.returncode == 0, expect_ok, result.stdout + result.stderr)
                return result.stdout

            git("init", "--quiet")
            for key, value in [("user.email", "qa@example.invalid"), ("user.name", "QA"),
                               ("commit.gpgsign", "false"), ("tag.gpgsign", "false")]:
                git("config", key, value)
            project = root / "muse-connector"
            rust = project / "src-tauri"
            rust.mkdir(parents=True)
            for manifest in [project / "package.json", rust / "tauri.conf.json"]:
                manifest.write_text(json.dumps({"version": "1.2.3"}), encoding="utf-8")
            (rust / "Cargo.toml").write_text('[package]\nversion = "1.2.3"\n', encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "release source")
            source = git("rev-parse", "HEAD")
            git("tag", "v1.2.3")
            git("commit", "--allow-empty", "-qm", "dispatch branch")
            dispatcher = git("rev-parse", "HEAD")
            self.assertIn(source, resolve("v1.2.3"))
            git("tag", "-fa", "v1.2.3", source, "-m", "annotated")
            self.assertIn(source, resolve("v1.2.3", "-EventCommit", git("rev-parse", "refs/tags/v1.2.3")))
            resolve("v1.2.3", "-EventCommit", dispatcher, expect_ok=False)
            resolve("v9.0.0", expect_ok=False)
            resolve("v1.2.3/invalid", expect_ok=False)
            git("tag", "v1.2.4")
            resolve("v1.2.4", expect_ok=False)
            (project / "package.json").write_text('{"version":"1.2.4"}', encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "inconsistent manifests")
            git("tag", "-f", "v1.2.3")
            resolve("v1.2.3", expect_ok=False)


if __name__ == "__main__":
    unittest.main()
