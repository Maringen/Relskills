# Relskills

An HR knowledge graph of employees, skills, positions, departments and
projects, stored in Relate and explored through a Cytoscape.js dashboard.

New project inspired by [HRGraph2](https://github.com/Maringen/HRGraph2): an HR
knowledge graph with a Cytoscape.js graph view, served by a backend.

**Relskills** stores *skills* and the *relationships* between people, skills,
positions, departments and projects in a graph database, and visualizes it with
the Cytoscape view.

## Use case

The project answers questions like *"who knows Python?"*, *"who reports to
John Smith?"* or *"how many employees are in Engineering?"* over a single
connected dataset. The relationships are the point: an employee is
`PROFICIENT_IN` a skill, `HAS_POSITION` at a role, `WORKS_IN` a department,
`WORKS_ON` a project and `REPORTS_TO` a manager, so a skill can be followed to
the people who have it, and a person to their team and projects.

## How it uses Relate

- **Mode:** single file (`RELATE_DATABASE=./relskills.rl`, or
  `/data/relskills.rl` in the container). `:memory:` is supported and used for
  ephemeral runs and tests.
- **Why this mode:** Relate is embedded, so there is no database server to
  install or operate. A single file is trivial to mount as a Docker volume,
  back up or reset (delete it), and it persists the whole demo graph across
  restarts. In-memory mode keeps tests and throwaway queries isolated.
- **What the graph models:** `Employee`, `Skill`, `Position`, `Department` and
  `Project` nodes, connected by `PROFICIENT_IN`, `HAS_POSITION`, `WORKS_IN`,
  `WORKS_ON` and `REPORTS_TO`. Cypher is executed through the `relate` crate
  (`Connection::query` / `query_with_params`), and relationships are written
  with `MERGE` match-or-create semantics.

## Setup and run

Prerequisites: a Rust toolchain (rustup), or Docker for the container path.

```bash
cargo run                          # http://127.0.0.1:5000
# or
docker compose up --build          # same dashboard, data on a volume
```

A first result in seconds:

```bash
curl http://127.0.0.1:5000/health
curl http://127.0.0.1:5000/graph
curl -X POST http://127.0.0.1:5000/query \
  -H 'Content-Type: application/json' \
  -d '{"query":"MATCH (e:Employee) RETURN count(e) AS employees"}'
```

Then open <http://127.0.0.1:5000> for the graph view and the Query Chat. See
[Quick start](#quick-start) and [Docker](#docker) for environment variables.

## Where the data lives

- Local runs: `./relskills.rl` (single file, gitignored).
- Docker: `/data/relskills.rl` inside the container, on the
  `relskills-data` volume.

## Database: Relate (Neo4j)

Instead of FalkorDB / Graphiti, this project uses
[Relate](https://relatedb.ai) — the embedded graph database from Neo4j.

- Rust client: the `relate` crate from [relatedb/relate](https://github.com/relatedb/relate)
- Open a store: `Database::open("./relskills.rl")` (or `":memory:"`)
- Query / write with Cypher through `Connection::query` / `query_with_params`

Relationships are created with Cypher's match-or-create semantics
(`MERGE`), i.e. the same behaviour as Neo4j's `RELATE` clause: when the pattern
already exists the relationship is reused, otherwise it is created.

```cypher
MATCH (source:Employee {id: $source_id}), (target:Skill {id: $target_id})
MERGE (source)-[r:PROFICIENT_IN]->(target)
SET r += $props
```

## Stack

- **Relate** (Neo4j embedded graph database) — storage & Cypher engine (`relate` Rust crate)
- **Axum** + **Tokio** — HTTP API layer
- **Cytoscape.js** (via `cytoscape`, `layout-base`, `cose-base`, `cytoscape-fcose`) — graph visualization
- **Rust** — backend

## Project layout

```
Relskills/
├── Cargo.toml                 # Rust backend (axum, tokio, relate)
├── src/
│   ├── main.rs                 # Axum server (routes, state, error handling)
│   └── graph.rs                # RelskillsGraph — Relate-backed graph service
├── static/
│   ├── graph-view-cytoscape.html   # Cytoscape view (copied from HRGraph2)
│   └── demos/demoday.html          # Self-contained product demo
├── scripts/
│   └── record-demo.mjs         # Records the demo walkthrough to MP4
├── Dockerfile                 # Multi-stage container build
├── docker-compose.yml         # One-command build + run with a data volume
├── .env.example
└── README.md
```

## Quick start

```bash
cargo run          # needs a Rust toolchain (rustup); fetches the `relate` crate on first build
```

The backend opens the Relate store configured through the `RELATE_DATABASE`
environment variable (default: `./relskills.rl`).

When the store is empty, the demo graph shown by the dashboard is merged into
it on startup so the Query Chat has data to answer questions about. Set
`RELSKILLS_SEED=0` to start with an empty store instead. Set
`RELSKILLS_DEBUG_NL=1` to log the Cypher statement and bound parameters each
natural-language question compiles to — handy when an answer looks wrong.

The API / dashboard is served at <http://127.0.0.1:5000>.

| Service | URL |
| --- | --- |
| API / dashboard | <http://127.0.0.1:5000> |
| Relate store | `./relskills.rl` (single file) or `:memory:` |

### HTTPS

The server speaks HTTPS when both `TLS_CERT` and `TLS_KEY` are set to PEM
files; otherwise it stays on plain HTTP. In deployment, use Let's Encrypt
certificates:

```bash
sudo certbot certonly --standalone -d example.com   # needs port 80 reachable
# behind a proxy:  --webroot -w /var/www/html
# no inbound port: --manual --preferred-challenges dns

TLS_CERT=/etc/letsencrypt/live/example.com/fullchain.pem \
TLS_KEY=/etc/letsencrypt/live/example.com/privkey.pem cargo run
# → https://example.com:5000
```

Let's Encrypt only issues for public domain names, never for `localhost` or a
bare IP. For local development, use a self-signed certificate instead (the
browser warns once):

```bash
mkdir -p certs
openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 3650 \
  -keyout certs/localhost-key.pem -out certs/localhost-cert.pem \
  -subj "/CN=localhost" \
  -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"
TLS_CERT=certs/localhost-cert.pem TLS_KEY=certs/localhost-key.pem cargo run
```

Renewals need no restart: certbot rewrites the PEM files and the server reloads
them on `SIGHUP`.

```bash
sudo certbot renew
sudo kill -HUP $(pgrep -x relskills)
```

`certs/` is gitignored. For the container, mount `/etc/letsencrypt` read-only
and set the two variables (see the commented block in
[`docker-compose.yml`](docker-compose.yml)); the published port keeps working,
only the scheme changes.

## Docker

A multi-stage `Dockerfile` builds a small runtime image (Debian slim, non-root
user) and persists the graph store on a volume.

```bash
# Build and run with Compose (recommended)
docker compose up --build

# …or plain Docker
docker build -t relskills .
docker run --rm -p 127.0.0.1:5000:5000 -v relskills-data:/data relskills
```

The dashboard is then available at <http://localhost:5000>. The container
listens on `0.0.0.0` internally (port publishing requires it), but Compose and
the `docker run` command above publish it on `127.0.0.1` only; see
[Security](#security) before changing that.

Container settings (all optional; defaults shown):

| Variable | Default | Purpose |
| --- | --- | --- |
| `BIND_ADDR` | `0.0.0.0:5000` (container) / `127.0.0.1:5000` (local) | Listen address |
| `STATIC_DIR` | `/app/static` (container) / the repo's `static/` (local) | Where `graph-view-cytoscape.html` is read from |
| `RELATE_DATABASE` | `/data/relskills.rl` (container) / `./relskills.rl` (local) | Relate store |
| `RELSKILLS_SEED` | `1` | Seed the demo graph when the store is empty; `0` starts empty (the dashboard then renders an empty graph) |
| `TLS_CERT` / `TLS_KEY` | unset | PEM certificate and key; both set serve HTTPS instead of HTTP |

The `/data` volume keeps the demo graph across restarts; delete the volume to
re-seed from scratch. For `cargo run`, export the same variables in your shell
(or `source` a file) — [`.env.example`](.env.example) lists them with defaults.

### Security

The API is **read-only for everyone and write-capable for the admin**:

- Public, no credential: the pages (`/`, `/org`, `/network`,
  `/demos/demoday.html`, `/vendor/…`), `GET /health`, `GET /graph`, and
  `POST /query` in natural mode (it only compiles to read-only Cypher).
- Admin only: `POST /relate`, `POST /employees|skills|departments|positions|projects`
  and `POST /query` in Cypher mode, which runs arbitrary Cypher including
  writes.

The admin credential is a single bearer token from `ADMIN_TOKEN`:

```bash
ADMIN_TOKEN=change-me cargo run
curl -X POST http://127.0.0.1:5000/employees \
  -H 'Authorization: Bearer change-me' -H 'Content-Type: application/json' \
  -d '{"id":"emp_x","name":"Ada"}'
```

Without `ADMIN_TOKEN` the server starts in read-only mode: write routes and
raw Cypher answer 401. The token is compared in constant time and never
logged; a refused request gets `{"error":"admin token required"}`.

The login page at `/login` offers both choices: "continue as viewer" needs no
credential, "sign in as admin" validates the token against `GET /me`. The
choice and the token live in the browser's `sessionStorage` for that tab; the
dashboard shows the current role and a login/logout link.

This is a coarse model: one shared token, no per-user accounts, no audit log,
no rate limit and no CORS policy. It stops accidental or casual writes, not a
determined attacker who holds the token.

So the server binds `127.0.0.1:5000` by default, the image is published as
`127.0.0.1:5000:5000` in `docker-compose.yml`, and the README's Docker command
does the same. If you put it on a LAN, VPN or public host, put an authenticating
proxy in front of it and restrict what `/query` may run — or say goodbye to the
data. Labels and relationship types are validated as bare identifiers, so a
`rel_type` cannot smuggle extra Cypher clauses, but that is input hygiene, not
access control.

## API endpoints

| Method | Endpoint | Description |
| --- | --- | --- |
| GET | `/` | Serves the Cytoscape graph view |
| GET | `/org` | Serves the org chart view (employees by department and reporting line) |
| GET | `/login` | Login page: continue as viewer or sign in as admin |
| GET | `/me` | The caller's role from the bearer token: `admin` or `viewer` |
| GET | `/network` | Serves the vis-network view (search, filters, node details, query chat) |
| GET | `/graph` | Returns `{nodes: [...], edges: [...]}` for the Cytoscape view |
| POST | `/query` | Runs Cypher or natural-language queries (see below) |
| POST | `/relate` | Creates (merges) a relationship between two nodes |
| POST | `/employees` | Creates or updates an `Employee` (by `id`) |
| POST | `/skills` | Creates or updates a `Skill` (by `id`) |
| POST | `/departments` | Creates or updates a `Department` (by `id`) |
| POST | `/positions` | Creates or updates a `Position` (by `id`) |
| POST | `/projects` | Creates or updates a `Project` (by `id`) |
| GET | `/health` | Health check |

### Query modes

`POST /query` accepts `{"query": "...", "mode": "natural" | "cypher"}`.
A Cypher statement that fails to parse or run is answered with **400** and the
engine's message; the natural-language path returns a localized help message
instead of an error when it cannot understand the question.

`mode` is optional: when omitted, the query is treated as Cypher if it starts
with a Cypher keyword (`MATCH`, `RETURN`, `CREATE`, …), otherwise as a natural
question. In `natural` mode the server parses the question into an intent plus
resolved entity slots and renders it as a parameterised Cypher query. It
understands **English, French, Italian and German**, for example:

| Question | Answer |
| --- | --- |
| *"Who knows Python?"* / *"Qui connaît Python ?"* | employees with that skill |
| *"How many employees in Engineering?"* | count scoped to the department |
| *"What skills does John Smith have?"* | that employee's skills |
| *"Which department does John Smith work in?"* | that employee's department |
| *"Who is John Smith's manager?"* | the manager |
| *"Who reports to John Smith?"* | direct reports |
| *"Who works as CTO?"* | employees in a position |
| *"How many engineers are there?"* | count by role synonym |

Skills, departments, positions, projects and employees are resolved against
the live graph with accent folding, initials (`HR` → `Human Resources`) and a
one-edit typo fallback. Values are bound as query parameters, never spliced
into the Cypher text.

Two guardrails keep the chat from answering a different question than the one
asked. A filter the graph cannot express (hired in 2024, salary, office,
degree) returns a localized "I can't filter by … yet" message instead of a
confident total. A question naming several entities where one is required asks
the user to pick one instead of silently answering about the first. Anything
else that cannot be parsed returns a localized help message rather than an
error. The dashboard's **NL / Cypher** toggle sends the matching mode and the
selected UI language.

### Example: relate an employee to a skill

```json
POST /relate
{
  "source_label": "Employee",
  "source_id": "emp_1",
  "target_label": "Skill",
  "target_id": "skill_python",
  "rel_type": "PROFICIENT_IN",
  "properties": {"acquired_date": "2024-01-15", "proficiency_level": "Expert"}
}
```

which runs:

```cypher
MATCH (source:Employee {id: $source_id}), (target:Skill {id: $target_id})
MERGE (source)-[r:PROFICIENT_IN]->(target)
SET r += $props
```

## Cytoscape view

The Cytoscape view was copied from the HRGraph2 project
([`static/graph-view-cytoscape.html`](https://github.com/Maringen/HRGraph2/blob/main/static/graph-view-cytoscape.html))
and adapted for Relskills:

- Cytoscape.js + `cytoscape-fcose` (fast compound graph layout) from CDN
- Fetches `/graph` for the graph data, renders nodes / edges with typed colors
- Filter panel (node types, skills, departments, employees, positions, projects)
- Search, legend, zoom / fit controls, chat query panel (NL + Cypher mode)
- Org chart view at `/org`: departments, reporting trees and team members, with search, per-department filters, EN/FR/IT/DE labels and a detail panel
- Network view at `/network`: vis-network graph with search highlighting, type filters, entity jump list, node details and the query chat (NL + Cypher) wired to the backend
- NL query answers highlight the matched nodes (and the edges connecting them)
  in the graph view; the API returns their element ids in `highlights`
- Draggable filter / legend / chat panels, tooltips, neighborhood highlighting

## Product demo

[`static/demos/demoday.html`](static/demos/demoday.html) is a self-contained
walkthrough of the dashboard, served at <http://127.0.0.1:5000/demos/demoday.html>
and linked from the dashboard header. It mirrors the real Cytoscape chrome — the
header search, the Viewer/Admin chip, the Login link, the gradient Filters panel,
the legend, the view controls and the collapsible Query Chat — over a readable
subset of the seeded graph (13 of the 64 employees), in six guided steps
(browse by skill → search the graph → ask in plain English → org chart →
network view → sign in as admin and run Cypher, EN/FR/IT/DE). Like the app, the
demo starts as a viewer: raw Cypher answers with "admin token required" until
the admin option on the login card is chosen.

Keyboard `←` / `→` change steps, `?step=N` deep-links one, and a host page can
drive it with `postMessage({type: "setStep", step: N})`.

### Recording the video

`scripts/record-demo.mjs` drives that page in headless Chrome over CDP, records
the screen with `Page.startScreencast` and encodes the result with `ffmpeg`
(driver: [`scripts/lib/film.mjs`](scripts/lib/film.mjs)). Nothing in the videos
is a mock-up: it is the real page, clicked and typed into.

```bash
cargo run &                       # the demo must be served
node scripts/record-demo.mjs      # square (default) → recordings/demo.mp4
node scripts/record-demo.mjs wide # → recordings/demo-16x9.mp4
node scripts/record-demo.mjs short# → recordings/demo-30s.mp4
```

Three cuts, all 30 fps H.264 in `yuv420p`:

| format | output | size | length | captions |
| --- | --- | --- | --- | --- |
| `square` | `recordings/demo.mp4` | 1080×1080 | ~107 s | none — the app carries itself |
| `wide` | `recordings/demo-16x9.mp4` | 1920×1080 | ~107 s | step captions in a dark side panel |
| `short` | `recordings/demo-30s.mp4` | 1080×1080 | ~41 s | step captions under the app |

The full walkthrough shows the whole graph, filtering to Python, opening a skill
node, searching for `python` and `kubernetes`, two Query Chat answers in natural
language, a viewer's Cypher request refused with “admin token required”, the org
chart, the network view with its toolbar (relationship labels, physics), a
language switch (EN → FR → IT → EN), an admin sign-in that unlocks raw Cypher
and returns its results, and a re-layout. The short cut keeps one answer and one
follow-up, flashes both new views, signs in as admin and drops the language
switch.

Options: `--out=path` writes somewhere else, `--preview` renders a short test
clip (no choreography) so the dressing, panel geometry and caption layout can be
checked in seconds. Caption text, panel geometry and choreography live in
`scripts/record-demo.mjs`; the film dressing (cursor, caption bars) is injected
into the page at record time, so the demo page itself stays untouched.

Requirements: a Chromium binary (`CHROME_BIN`, defaults to Brave) and `ffmpeg`
on `PATH`, plus the app serving the page (`DEMO_URL`, default
`http://127.0.0.1:5000/demos/demoday.html`).

## License

MIT-style sample code inspired by the HRGraph2 project.
