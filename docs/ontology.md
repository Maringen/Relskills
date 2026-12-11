# Relskills graph ontology

Derived from the live store (`/data/relskills.rl`, served on `localhost:5001`)
via `db.labels()`, `db.relationshipTypes()`, `db.propertyKeys()` and per-label
property keys. The formal catalog (`CALL db.ontology.get()`) is enabled on the
server but no ontology document is stored yet, so this is the schema the data
actually holds.

## Node labels

| Label | Properties | Count |
| --- | --- | --- |
| `Employee` | `id`, `name`, `email`*, `hire_date`* | 65 |
| `Skill` | `id`, `name` | 15 |
| `Position` | `id`, `title`, `level`† | 14 |
| `Department` | `id`, `name` | 5 |
| `Project` | `id`, `name` | 3 |

\* on 51 of 65 employees · † only the CEO position

## Relationship types

All relationships carry no properties.

| Type | From → To | Count |
| --- | --- | --- |
| `HAS_POSITION` | `Employee` → `Position` | 65 |
| `WORKS_IN` | `Employee` → `Department` | 64 |
| `PROFICIENT_IN` | `Employee` → `Skill` | 24 |
| `REPORTS_TO` | `Employee` → `Employee` | 9 |
| `WORKS_ON` | `Employee` → `Project` | 8 |

## Diagram

```mermaid
graph LR
  Employee["Employee<br/>id, name, email, hire_date"]
  Position["Position<br/>id, title, level"]
  Department["Department<br/>id, name"]
  Skill["Skill<br/>id, name"]
  Project["Project<br/>id, name"]

  Employee -- "HAS_POSITION (65)" --> Position
  Employee -- "WORKS_IN (64)" --> Department
  Employee -- "PROFICIENT_IN (24)" --> Skill
  Employee -- "WORKS_ON (8)" --> Project
  Employee -- "REPORTS_TO (9)" --> Employee
```

A rendered version is in [`ontology.svg`](ontology.svg).
