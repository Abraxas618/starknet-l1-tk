"""Tests of wait-for-bot-reviews.sh, with stubs in place of `gh` and `sleep`.

Run with `python3 -m unittest discover -s .github/scripts -p 'wait_for_bot_reviews_test.py'`.
"""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("wait-for-bot-reviews.sh")
HEAD_SHA = "ab" * 20
PR_NUMBER = "7"
REPOSITORY_ID = "11"

# Answers a request for the check runs from the file of that poll, or of the last one there is,
# and a request for the PR's reviews with none.
GH_STUB = """#!/usr/bin/env bash
set -euo pipefail
case "$*" in
  *"/commits/$HEAD_SHA/check-runs?"*)
    poll=$(($(cat "$STUB_DIR/polls") + 1))
    echo "$poll" > "$STUB_DIR/polls"
    while [[ ! -e $STUB_DIR/check_runs.$poll ]]; do poll=$((poll - 1)); done
    cat "$STUB_DIR/check_runs.$poll" ;;
  *"/pulls/$PR_NUMBER/reviews?"*) ;;
  *) echo "unexpected call: gh $*" >&2; exit 1 ;;
esac
"""


def starky(status="completed", conclusion="success"):
    return {
        "id": 1, "name": "Starky", "app": {"id": 5132634}, "head_sha": HEAD_SHA,
        "external_id": f"github-pr-review:v1:{REPOSITORY_ID}:{PR_NUMBER}:{HEAD_SHA}",
        "status": status, "conclusion": conclusion,
        "output": {"summary": "Starky posted its review of this commit."},
    }


def bugbot(status="completed", conclusion="success", result="Bugbot completed review"):
    return {
        "id": 2, "name": "Cursor Bugbot", "app": {"id": 1210556}, "head_sha": HEAD_SHA,
        "external_id": "", "status": status, "conclusion": conclusion,
        "output": {"summary": f"Bugbot Analysis Progress\n\n**Final Result:** {result}"},
    }


class WaitForBotReviewsTest(unittest.TestCase):
    def wait(self, *polls, max_wait_secs):
        """Runs the script on the check runs of each poll, the last of which repeats.

        Returns its exit code, its `::error::` lines and the number of polls it made.
        """
        with tempfile.TemporaryDirectory() as directory:
            stub_dir = Path(directory)
            for name, body in {"gh": GH_STUB, "sleep": "#!/bin/sh\n"}.items():
                (stub_dir / name).write_text(body)
                (stub_dir / name).chmod(0o755)
            (stub_dir / "polls").write_text("0")
            for number, check_runs in enumerate(polls, start=1):
                lines = "".join(json.dumps(check_run) + "\n" for check_run in check_runs)
                (stub_dir / f"check_runs.{number}").write_text(lines)
            finished = subprocess.run(
                ["bash", str(SCRIPT)], capture_output=True, text=True, timeout=30,
                env={
                    "PATH": f"{stub_dir}{os.pathsep}{os.environ['PATH']}",
                    "STUB_DIR": str(stub_dir), "HEAD_SHA": HEAD_SHA, "PR_NUMBER": PR_NUMBER,
                    "GITHUB_REPOSITORY": "owner/repo", "GITHUB_REPOSITORY_ID": REPOSITORY_ID,
                    "MAX_WAIT_SECS": str(max_wait_secs),
                },
            )
            self.assertEqual(finished.stderr, "")
            errors = [line for line in finished.stdout.splitlines() if line.startswith("::error::")]
            return finished.returncode, errors, int((stub_dir / "polls").read_text())

    def test_passes_once_both_apps_reviewed(self):
        self.assertEqual(self.wait([starky(), bugbot()], max_wait_secs=0), (0, [], 1))

    def test_keeps_polling_before_the_deadline(self):
        polls = [], [starky(), bugbot(status="in_progress")], [starky(), bugbot()]
        self.assertEqual(self.wait(*polls, max_wait_secs=60), (0, [], 3))

    def test_names_an_app_that_never_started_at_the_deadline(self):
        for check_runs, app, request in [
            ([starky()], "Cursor Bugbot", "bugbot run"),
            ([bugbot()], "Starky", "/starky review"),
        ]:
            with self.subTest(app=app):
                error = (
                    f"::error::{app} never started on {HEAD_SHA}. Comment '{request}' on the PR "
                    "and, once it has reviewed, rerun Bugbot Gate and Merge Gatekeeper with the "
                    "commands in AGENTS.md."
                )
                self.assertEqual(self.wait(check_runs, max_wait_secs=0), (1, [error], 1))

    def test_names_an_app_still_reviewing_at_the_deadline(self):
        check_runs = [starky(), bugbot(status="in_progress", conclusion=None)]
        error = (
            f"::error::Cursor Bugbot is still reviewing {HEAD_SHA}. Once it finishes, rerun Bugbot "
            "Gate and Merge Gatekeeper with the commands in AGENTS.md."
        )
        self.assertEqual(self.wait(check_runs, max_wait_secs=0), (1, [error], 1))

    def test_names_both_apps_when_neither_reviewed(self):
        exit_code, errors, _ = self.wait([], max_wait_secs=0)
        self.assertEqual(exit_code, 1)
        self.assertEqual(
            [error.split(" never started on ")[0] for error in errors],
            ["::error::Starky", "::error::Cursor Bugbot"],
        )

    def test_fails_at_once_on_a_review_that_did_not_complete(self):
        check_runs = [starky(), bugbot(conclusion="skipped", result="Bugbot skipped this commit")]
        error = (
            "::error::A review did not complete. Inspect the app check, request a fresh review on "
            "this commit, and rerun Bugbot Gate."
        )
        self.assertEqual(self.wait(check_runs, max_wait_secs=60), (1, [error], 1))


if __name__ == "__main__":
    unittest.main()
