# Relskills — Knowledge Graph of Skills & Relationships

New project inspired by [HRGraph2](https://github.com/Maringen/HRGraph2): an HR
knowledge graph with a Cytoscape.js graph view, served by a backend.

**Relskills** stores *skills* and the *relationships* between people, skills,
positions, departments and projects in a graph database, and visualizes it with
the Cytoscape view.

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
│   └── graph-view-cytoscape.html   # Cytoscape view (copied from HRGraph2)
├── .env.example
└── README.md
```

## Quick start

```bash
cargo run          # needs a Rust toolchain (rustup); fetches the `relate` crate on first build
```

The backend opens the Relate store configured through the `RELATE_DATABASE`
environment variable (default: `./relskills.rl`).

The API / dashboard is served at <http://127.0.0.1:5000>.

| Service | URL |
| --- | --- |
| API / dashboard | <http://127.0.0.1:5000> |
| Relate store | `./relskills.rl` (single file) or `:memory:` |

## API endpoints

| Method | Endpoint | Description |
| --- | --- | --- |
| GET | `/` | Serves the Cytoscape graph view |
| GET | `/graph` | Returns `{nodes: [...], edges: [...]}` for the Cytoscape view |
| POST | `/query` | Runs a Cypher query, returns the result text |
| POST | `/relate` | Creates (merges) a relationship between two nodes |
| POST | `/employees` | Creates an `Employee` node |
| POST | `/skills` | Creates a `Skill` node |
| POST | `/departments` | Creates a `Department` node |
| POST | `/positions` | Creates a `Position` node |
| POST | `/projects` | Creates a `Project` node |
| GET | `/health` | Health check |

### Example: relate an employee to a skill

```json
POST /relate
{
  "source_label": "Employee",
  "source_id": "emp_1",
  "target_label": "Skill",
  "target_id": "skill_python",
  "type": "PROFICIENT_IN",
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
- Draggable filter / legend / chat panels, tooltips, neighborhood highlighting

## License

MIT-style sample code inspired by the HRGraph2 project.
