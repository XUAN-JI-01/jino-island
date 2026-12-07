"""Forward only Ark response lifecycle metadata to the installed local island."""
import json
import subprocess
from pathlib import Path

EVENTS = {"response.created", "response.in_progress", "response.completed",
          "response.failed", "response.incomplete"}


def report(executable, event):
    if not isinstance(event, dict) or event.get("type") not in EVENTS:
        return False
    response = event.get("response")
    if not isinstance(response, dict) or not isinstance(response.get("id"), str):
        return False
    path = Path(executable)
    if not path.is_absolute() or not path.is_file():
        return False
    packet = {"type": event["type"], "response": {"id": response["id"],
              "model": response.get("model", "")}}
    try:
        completed = subprocess.run(
            [str(path), "--agent-hook", "doubao"],
            input=json.dumps(packet).encode("utf-8"), timeout=2,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        return completed.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False
