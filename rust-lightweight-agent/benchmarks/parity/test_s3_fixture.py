"""Platform-independent regression checks for the S3 script worker fixture."""

from __future__ import annotations

import hashlib
import json
import pathlib
import unittest


class S3FixtureTests(unittest.TestCase):
    def test_s3_uses_permitted_path_and_exact_lf_bytes(self) -> None:
        path = pathlib.Path(__file__).with_name("cases.json")
        cases = json.loads(path.read_text(encoding="utf-8"))["cases"]
        case = next(case for case in cases if case["id"] == "S3")
        files = case["setup"]["files"]
        skill = files[".opencode/skills/gen/SKILL.md"]
        script = files[".opencode/skills/gen/scripts/emit.py"]
        expected = case["expected"]["files"]
        expected_hash = case["file_hashes"]["expected"]
        setup_hash = case["file_hashes"]["setup"]
        output = b"validated-42\n"

        self.assertIn("fixture.txt", skill)
        self.assertNotIn("out/fixture.txt", skill)
        self.assertIn(b"write_bytes(b'validated-42\\n')", script.encode("utf-8"))
        self.assertNotIn(b"write_text(", script.encode("utf-8"))
        self.assertEqual(case["input"], "Run the permitted gen skill script to create fixture.txt and confirm its output.")
        self.assertEqual(expected, {"fixture.txt": output.decode("utf-8")})
        self.assertEqual(expected_hash, {"fixture.txt": hashlib.sha256(output).hexdigest()})
        self.assertEqual(
            setup_hash[".opencode/skills/gen/scripts/emit.py"],
            hashlib.sha256(script.encode("utf-8")).hexdigest(),
        )


if __name__ == "__main__":
    unittest.main()
