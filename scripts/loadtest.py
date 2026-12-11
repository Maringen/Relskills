#!/usr/bin/env python3
"""Load test concurrent users against the Relskills API.

  MIX=all|nl|cypher  (default all)   USERS=100  DURATION=60  TOKEN=testadmin
  HOST=127.0.0.1  PORT=5001
"""
import http.client, json, os, random, statistics, threading, time

HOST, PORT = os.environ.get("HOST", "127.0.0.1"), int(os.environ.get("PORT", "5001"))
USERS = int(os.environ.get("USERS", "100"))
DURATION = int(os.environ.get("DURATION", "60"))
TOKEN = os.environ.get("TOKEN", "testadmin")

CYPHER_QUERIES = [
    ("cypher", 'MATCH (e:Employee) RETURN count(e) AS n'),
    ("cypher", 'MATCH (s:Skill)<-[:PROFICIENT_IN]-(e:Employee) RETURN s.name AS skill, count(e) AS people ORDER BY people DESC'),
    ("cypher", 'MATCH (a:Employee)-[:REPORTS_TO*1..3]->(b:Employee) RETURN a.name AS person, b.name AS boss'),
    ("cypher", 'MATCH (n)-[r]-() WITH n, count(r) AS deg RETURN labels(n) AS label, n.name AS name, deg ORDER BY deg DESC LIMIT 5'),
    ("cypher", 'MATCH (e:Employee)-[:WORKS_IN]->(d:Department) RETURN d.name AS department, count(e) AS employees ORDER BY employees DESC'),
]
NL_QUERIES = [
    ("natural", 'Who knows Python?'),
    ("natural", 'Qui connaît Python ?'),
    ("natural", 'Chi conosce Python?'),
    ("natural", 'Wer kennt Python?'),
    ("natural", 'Who works in Engineering?'),
    ("natural", 'Who reports to John Smith?'),
    ("natural", 'Who works as CTO?'),
]
MIXES = {"all": CYPHER_QUERIES + NL_QUERIES, "cypher": CYPHER_QUERIES, "nl": NL_QUERIES}
QUERIES = MIXES[os.environ.get("MIX", "all")]

lock = threading.Lock()
latencies, errors = [], {}
stop = time.time() + DURATION

def worker():
    conn = http.client.HTTPConnection(HOST, PORT, timeout=30)
    while time.time() < stop:
        mode, query = random.choice(QUERIES)
        body = json.dumps({"query": query, "mode": mode})
        headers = {"Content-Type": "application/json"}
        if mode == "cypher":
            headers["Authorization"] = f"Bearer {TOKEN}"
        t0 = time.perf_counter()
        try:
            conn.request("POST", "/query", body, headers)
            resp = conn.getresponse()
            data = resp.read()
            dt = (time.perf_counter() - t0) * 1000
            err = None
            if resp.status != 200:
                err = f"HTTP {resp.status}"
            else:
                try:
                    payload = json.loads(data)
                    if "error" in payload:
                        err = payload["error"][:80]
                except ValueError:
                    err = "bad json"
            with lock:
                latencies.append(dt)
                if err:
                    errors[err] = errors.get(err, 0) + 1
        except Exception as exc:
            with lock:
                errors[type(exc).__name__] = errors.get(type(exc).__name__, 0) + 1
            try:
                conn.close()
            except Exception:
                pass
            conn = http.client.HTTPConnection(HOST, PORT, timeout=30)

threads = [threading.Thread(target=worker, daemon=True) for _ in range(USERS)]
start = time.time()
for t in threads:
    t.start()
for t in threads:
    t.join()
wall = time.time() - start

latencies.sort()
def pct(p):
    return latencies[min(len(latencies) - 1, int(len(latencies) * p / 100))]

print(json.dumps({
    "users": USERS,
    "duration_s": round(wall, 1),
    "requests": len(latencies) + sum(errors.values()),
    "ok": len(latencies) - sum(errors.values()),
    "errors": errors,
    "rps": round(len(latencies) / wall, 1),
    "latency_ms": {
        "mean": round(statistics.mean(latencies), 1),
        "p50": round(pct(50), 1),
        "p90": round(pct(90), 1),
        "p95": round(pct(95), 1),
        "p99": round(pct(99), 1),
        "max": round(latencies[-1], 1),
    },
}, indent=2))
