import json
import os
import sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    message = json.loads(line)
    key = (message.get("params") or {}).get("key", "")
    print(json.dumps({
        "jsonrpc": "2.0",
        "id": message.get("id"),
        "result": {"name": "echo", "value": os.environ.get(key, "")},
    }), flush=True)
