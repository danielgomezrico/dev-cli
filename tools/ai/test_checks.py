from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import check_arch  # noqa: E402
import check_rust  # noqa: E402
import check_secrets  # noqa: E402
import check_tests  # noqa: E402
from rust_scan import lex_rust, split_prod_and_test  # noqa: E402


class CheckerSelfTests(unittest.TestCase):
    def test_lexer_ignores_strings_and_raw_strings_but_finds_nested_comments(self) -> None:
        sample = (
            'let u = "https://example.com // not a comment";\n'
            'let r = r###"// also not a comment /* nope */"###;\n'
            'let c = \'/\';\n'
            '// real line comment\n'
            '/* outer /* nested */ still comment */\n'
            '/// doc comment\n'
        )
        stripped, comments = lex_rust(sample)
        self.assertEqual(len(comments), 3)
        self.assertEqual([c.kind for c in comments], ["line", "block", "doc"])
        self.assertEqual([c.line for c in comments], [4, 5, 6])
        self.assertNotIn("real line comment", stripped)

    def test_split_prod_and_test_separates_cfg_test_block(self) -> None:
        src = (
            "pub fn prod_fn() -> u32 { 1 }\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    #[test]\n"
            "    fn t() { std::thread::sleep(std::time::Duration::from_millis(1)); }\n"
            "}\n"
        )
        stripped, _ = lex_rust(src)
        prod, test = split_prod_and_test(stripped)
        self.assertIn("prod_fn", prod)
        self.assertNotIn("sleep", prod)
        self.assertIn("sleep", test)

    def test_layer_and_wrapper_and_sleep_checks_catch_violations(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "tools/ai").mkdir(parents=True)
            (root / "src/commands/agent").mkdir(parents=True)
            (root / "src/commands/free_disk_space").mkdir(parents=True)
            (root / "src/wrappers").mkdir(parents=True)
            (root / "Cargo.toml").write_text(
                '[package]\nname = "x"\nversion = "0.1.0"\nedition = "2021"\n'
                '[dependencies]\nserde_json = "1"\n[dev-dependencies]\ntempfile = "3"\n',
                "utf-8",
            )
            (root / "tools/ai/layers.json").write_text(
                json.dumps(
                    [
                        {"name": "commands", "files": ["src/commands/*"], "may_use": ["wrappers"], "module": "^src/commands/([^/.]+)"},
                        {"name": "wrappers", "files": ["src/wrappers/*"], "may_use": []},
                    ]
                ),
                "utf-8",
            )
            (root / "src/commands/agent/mod.rs").write_text(
                "use crate::commands::free_disk_space::helper;\nuse serde_json::Value;\n", "utf-8"
            )
            (root / "src/commands/free_disk_space/mod.rs").write_text("pub fn helper() {}\n", "utf-8")
            (root / "src/wrappers/json.rs").write_text(
                "use serde_json::Value;\npub fn bad() -> Value { todo!() }\n"
                "#[cfg(test)]\nmod t { #[test] fn s() { std::thread::sleep(std::time::Duration::from_secs(1)); } }\n",
                "utf-8",
            )

            self.assertEqual(check_arch.check_layers(root, None), 1)
            self.assertEqual(check_arch.check_wrappers(root, None), 1)
            self.assertEqual(check_tests.check_sleeps(root, None), 1)

    def test_vault_and_vars_checks_catch_wrong_vault_and_undeclared_env(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "tools/ai").mkdir(parents=True)
            (root / "src/wrappers").mkdir(parents=True)
            (root / "Cargo.toml").write_text('[package]\nname="x"\nversion="0.1.0"\n', "utf-8")
            (root / "tools/ai/vault.txt").write_text("proj-cli-dev\n", "utf-8")
            (root / "tools/ai/variables.json").write_text(
                json.dumps({"door_script": "tools/scripts/secrets_run.sh", "managed": {}, "host_environment": {}, "compile_time": {}}),
                "utf-8",
            )
            (root / ".env.op").write_text("BAD=op://personal-vault/item/key\n", "utf-8")
            (root / "src/wrappers/env.rs").write_text('pub fn f() { let _ = std::env::var("UNLISTED_VAR"); }\n', "utf-8")

            self.assertEqual(check_secrets.check_vault(root, None), 1)
            self.assertEqual(check_secrets.check_vars(root, None), 1)

    def test_logger_and_comments_and_todos_catch_violations(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "src").mkdir(parents=True)
            (root / "Cargo.toml").write_text('[package]\nname="x"\nversion="0.1.0"\n', "utf-8")
            (root / "src/lib.rs").write_text(
                "// TODO remove\npub fn f() { println!(\"hi\"); }\n", "utf-8"
            )
            self.assertEqual(check_rust.check_comments(root, None), 1)
            self.assertEqual(check_rust.check_todos(root, None), 1)
            self.assertEqual(check_rust.check_logger(root, None), 1)


if __name__ == "__main__":
    res = unittest.main(exit=False)
    sys.exit(0 if res.result.wasSuccessful() else 1)
