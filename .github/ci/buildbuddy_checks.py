"""Wait for every BuildBuddy workflow action to pass on one commit."""
import json
import os
from pathlib import Path
import re
import sys
import time
import urllib.parse
import urllib.request

TIMEOUT_SECONDS = 90 * 60


def action_names(config):
    names = re.findall(r"^  - name: (.+)$", config, flags=re.MULTILINE)
    if not names or len(set(names)) != len(names):
        raise ValueError("Expected unique BuildBuddy action names")
    return [name.strip().strip("\"'") for name in names]


def evaluate(statuses, names):
    """Return pending names; raise if an action failed. Statuses are newest first."""
    latest = {}
    for status in statuses:
        host = urllib.parse.urlsplit(status.get("target_url") or "").hostname or ""
        if host == "buildbuddy.io" or host.endswith(".buildbuddy.io"):
            latest.setdefault(status["context"], status)
    failed = [name for name in names if latest.get(name, {}).get("state") in ("failure", "error")]
    if failed:
        raise ValueError("BuildBuddy failed: " + ", ".join(
            f"{name} ({latest[name]['target_url']})" for name in failed))
    return [name for name in names if latest.get(name, {}).get("state") != "success"]


def fetch_statuses(repo, commit):
    statuses = []
    for page in range(1, 11):
        request = urllib.request.Request(
            f"https://api.github.com/repos/{repo}/commits/{commit}/statuses?per_page=100&page={page}",
            headers={"Authorization": f"Bearer {os.environ['GH_TOKEN']}",
                     "Accept": "application/vnd.github+json", "User-Agent": "buildbuddy-checks"})
        with urllib.request.urlopen(request, timeout=30) as response:
            batch = json.load(response)
        statuses += batch
        if len(batch) < 100:
            break
    return statuses


def main():
    commit = os.environ["COMMIT"]
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("COMMIT must be a full commit SHA")
    names = action_names(Path("buildbuddy.yaml").read_text())
    deadline = time.monotonic() + TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        try:
            statuses = fetch_statuses(os.environ["GITHUB_REPOSITORY"], commit)
        except OSError as error:
            print(f"GitHub status request failed, retrying: {error}", flush=True)
        else:
            pending = evaluate(statuses, names)
            if not pending:
                print("BuildBuddy passed: " + ", ".join(names))
                return
            print("Waiting for BuildBuddy: " + ", ".join(pending), flush=True)
        time.sleep(20)
    raise TimeoutError("BuildBuddy checks are still missing or pending")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, TimeoutError) as error:
        sys.exit(str(error))
