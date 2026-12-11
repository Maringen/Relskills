# Relskills performance notes

Baseline measured with `scripts/loadtest.py` (100 concurrent users, 60 s,
against `localhost:5001`):

| Mix | Throughput | p50 | p95 | p99 | Errors |
| --- | --- | --- | --- | --- | --- |
| Mixed (Cypher + NL) | ~965 req/s | 101 ms | 122 ms | 147 ms | 0 |
| Natural language only | ~642 req/s | 154 ms | 166 ms | 194 ms | 0 |

Recommendations, ordered by impact.

## 1. Remove the global graph mutex (biggest win)

`AppState.graph: Arc<tokio::sync::Mutex<RelskillsGraph>>` serializes *every*
request, read or write. Relate is MVCC: reads pin a snapshot under a short
publication guard, and `Database::connect(&self)` works from many threads.
`Database` is just `Arc<Shared>`; only `Connection` is thread-local (`!Sync`,
it holds a `RefCell`).

So `spawn_blocking` buys nothing today: 100 blocking threads queue on one
lock. Hold `Arc<Database>` instead and create one `Connection` per blocking
task. Keep the write path serialized only if you care about avoiding
write-conflict retries (the engine already reports them, exit code 5).

## 2. Pool connections instead of `connect()` per query

`graph.rs::run()` calls `self.database.connect()?` on every statement. Each
`Connection` lazily spawns a 64 MiB query worker and joins it on drop, so
every request pays thread creation and teardown. A thread-local connection
(or a small object pool) removes that cost. This matters much more once #1
lets requests run in parallel.

## 3. Cache the entity index for NL queries

`run_natural_query()` calls `entity_index()`, which runs a full `MATCH (n)`
scan on every NL question. Build it at startup and invalidate on writes (or
maintain it incrementally). This likely explains most of the gap between NL
(642 req/s) and Cypher (965 req/s).

## 4. Add indexes on the lookup keys

Writes and id lookups use `{id: ...}` in `MERGE`/`MATCH`, but no indexes exist
(`SHOW INDEXES` returns nothing), so every `MERGE (e:Employee {id: $id})`
label-scans. Add:

```cypher
CREATE INDEX emp_id FOR (e:Employee) ON (e.id);
CREATE INDEX skill_id FOR (s:Skill) ON (s.id);
CREATE INDEX pos_id FOR (p:Position) ON (p.id);
CREATE INDEX dept_id FOR (d:Department) ON (d.id);
CREATE INDEX proj_id FOR (p:Project) ON (p.id);
```

## 5. Cache the `/graph` payload

`get_graph_data()` does two full scans (`MATCH (n) RETURN properties(n)` and
all relationships) plus JSON assembly on every dashboard load. It only
changes on writes: cache it and invalidate from the write handlers (or add an
ETag).

## 6. Smaller items

- **Tokio tuning**: `#[tokio::main]` defaults to one worker per core and up
  to 512 blocking threads. After #1, cap `max_blocking_threads` and the
  connection pool to the real concurrency; extra blocking threads only add
  memory.
- **Cargo profile**: `[profile.release] lto = "thin"`, `codegen-units = 1`
  for a few percent.
- **HTTP compression** for `/graph` and the static HTML (`tower-http`
  `CompressionLayer`).
- **Frontend**: the Cytoscape view refetches `/graph` on load; serve it with
  cache headers and diff instead of a full re-layout.
- **Measure before/after**: `cargo flamegraph` or `tokio-console`, and
  `scripts/loadtest.py` (supports `MIX`, `USERS`, `DURATION`, `TOKEN`,
  `HOST`, `PORT`).

Fastest experiment: implement #1 and #2 only, then rerun
`MIX=nl python3 scripts/loadtest.py` and compare p50 and throughput.
