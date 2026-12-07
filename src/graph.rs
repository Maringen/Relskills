//! Relskills knowledge graph.
//!
//! Storage is handled by Relate - the embedded graph database from Neo4j
//! (https://relatedb.ai) - through its Rust crate.

use relate::{Database, Error, QueryResult, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value as JsonValue};

pub struct RelskillsGraph {
    uri: String,
    database: Database,
}

impl RelskillsGraph {
    pub fn open(uri: &str) -> Result<Self, Error> {
        let database = Database::open(uri)?;
        let mut graph = Self {
            uri: uri.to_string(),
            database,
        };
        // Populate a fresh store with the demo graph the dashboard advertises,
        // so natural-language questions have data to answer. Set
        // RELSKILLS_SEED=0 to start with an empty store instead.
        let seed_enabled = std::env::var("RELSKILLS_SEED")
            .map(|v| v != "0")
            .unwrap_or(true);
        if seed_enabled {
            graph.seed_if_empty()?;
        }
        Ok(graph)
    }

    /// Merge the demo dataset into the store when it is empty.
    fn seed_if_empty(&mut self) -> Result<(), Error> {
        let result = self.run("MATCH (n) RETURN count(n) AS c", None)?;
        let count = result
            .rows
            .first()
            .and_then(|row| row.first())
            .map(|v| match v {
                Value::Int(i) => *i,
                _ => 0,
            })
            .unwrap_or(0);
        if count > 0 {
            return Ok(());
        }

        let sample = sample_graph();

        if let Some(nodes) = sample.get("nodes").and_then(|v| v.as_array()) {
            for node in nodes {
                let Some(kind) = node
                    .get("labels")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                else {
                    continue;
                };
                let Some(id) = node.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(label) = node.get("label").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !matches!(
                    kind,
                    "Employee" | "Department" | "Skill" | "Project" | "Position"
                ) {
                    continue;
                }
                let prop = if kind == "Position" { "title" } else { "name" };
                let query = format!("MERGE (n:{kind} {{id: $id}}) SET n.{prop} = $label");
                let mut params = BTreeMap::new();
                params.insert("id".to_string(), Value::String(id.into()));
                params.insert("label".to_string(), Value::String(label.into()));
                self.run(&query, Some(params))?;
            }
        }

        if let Some(edges) = sample.get("edges").and_then(|v| v.as_array()) {
            for edge in edges {
                let Some(rel) = edge.get("label").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(source) = edge.get("source").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(target) = edge.get("target").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !matches!(
                    rel,
                    "PROFICIENT_IN" | "WORKS_ON" | "REPORTS_TO" | "WORKS_IN" | "HAS_POSITION"
                ) {
                    continue;
                }
                let query =
                    format!("MATCH (a {{id: $source}}), (b {{id: $target}}) MERGE (a)-[:{rel}]->(b)");
                let mut params = BTreeMap::new();
                params.insert("source".to_string(), Value::String(source.into()));
                params.insert("target".to_string(), Value::String(target.into()));
                self.run(&query, Some(params))?;
            }
        }

        Ok(())
    }

    fn run(
        &mut self,
        cypher: &str,
        params: Option<BTreeMap<String, Value>>,
    ) -> Result<QueryResult, Error> {
        let mut conn = self.database.connect()?;
        match params {
            Some(p) => conn.query_with_params(cypher, p),
            None => conn.query(cypher),
        }
    }

    // ------------------------------------------------------------------
    // Health
    // ------------------------------------------------------------------
    pub fn health(&mut self) -> Result<JsonValue, Error> {
        Ok(json!({
            "status": "healthy",
            "database": self.uri,
            "timestamp": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0),
        }))
    }

    // ------------------------------------------------------------------
    // Graph data
    // ------------------------------------------------------------------
    pub fn get_graph_data(&mut self) -> Result<JsonValue, Error> {
        let nodes_result = self.run(
            "MATCH (n) RETURN elementId(n) AS id, labels(n) AS labels, properties(n) AS props",
            None,
        )?;

        let mut nodes: Vec<JsonValue> = Vec::new();
        for row in &nodes_result.rows {
            if row.len() < 3 {
                continue;
            }
            let id = value_to_string(&row[0]);
            let labels = value_labels(&row[1]);
            let map = value_map(&row[2]);
            let mut label = String::from("Node");
            if let Some(name) = map.get("name") {
                if let Some(s) = value_as_string(name) {
                    label = s;
                }
            }
            if let Some(title) = map.get("title") {
                if let Some(s) = value_as_string(title) {
                    label = s;
                }
            }
            nodes.push(json!({
                "id": id,
                "label": label,
                "labels": labels,
                "x": pseudo_random(&id),
                "y": pseudo_random(&id),
                "size": 2.0,
            }));
        }

        let edges_result = self.run(
            "MATCH (a)-[r]->(b) RETURN elementId(r) AS id, elementId(a) AS source, elementId(b) AS target, type(r) AS type",
            None,
        )?;
        let mut edges: Vec<JsonValue> = Vec::new();
        for row in &edges_result.rows {
            if row.len() < 4 {
                continue;
            }
            let id = value_to_string(&row[0]);
            let source = value_to_string(&row[1]);
            let target = value_to_string(&row[2]);
            let rel_type = value_to_string(&row[3]);
            edges.push(json!({
                "id": id,
                "source": source,
                "target": target,
                "label": rel_type,
            }));
        }

        Ok(json!({ "nodes": nodes, "edges": edges }))
    }

    // ------------------------------------------------------------------
    // Free-form Cypher query
    // ------------------------------------------------------------------
    pub fn run_query(&mut self, cypher: &str) -> Result<JsonValue, Error> {
        let result = self.run(cypher, None)?;
        let columns: Vec<String> = result
            .header
            .columns
            .iter()
            .map(|c| c.to_string())
            .collect();
        let mut lines: Vec<String> = Vec::new();
        for row in &result.rows {
            let mut parts: Vec<String> = Vec::new();
            for (i, col) in columns.iter().enumerate() {
                let val = if i < row.len() {
                    value_to_string(&row[i])
                } else {
                    "null".to_string()
                };
                parts.push(format!("{} = {}", col, val));
            }
            lines.push(parts.join(" | "));
        }
        if lines.is_empty() {
            return Ok(json!({ "result": "Query executed successfully. No results returned." }));
        }
        Ok(json!({ "result": lines.join("\n") }))
    }

    // ------------------------------------------------------------------
    // Natural-language query (Query Chat)
    // ------------------------------------------------------------------
    pub fn run_natural_query(&mut self, input: &str, lang: &str) -> Result<JsonValue, Error> {
        let entities = self.entity_index()?;
        let (cypher, params) = match crate::nl::translate(input, &entities) {
            crate::nl::Translation::Query(query) => (query.cypher, query.params),
            crate::nl::Translation::Clarify(clarification) => {
                return Ok(json!({
                    "result": crate::nl::clarification_text(&clarification, lang),
                    "highlights": [],
                }));
            }
            crate::nl::Translation::Help => {
                return Ok(json!({
                    "result": crate::nl::help_text(lang),
                    "highlights": [],
                }));
            }
        };
        if std::env::var("RELSKILLS_DEBUG_NL").is_ok() {
            eprintln!("nl: {input:?} -> {cypher} params={params:?}");
        }

        let params = if params.is_empty() {
            None
        } else {
            Some(
                params
                    .into_iter()
                    .map(|(key, value)| (key, Value::String(value.into())))
                    .collect(),
            )
        };

        let result = self.run(&cypher, params)?;
        let columns = &result.header.columns;

        let mut lines: Vec<String> = Vec::new();
        let mut highlights: BTreeSet<String> = BTreeSet::new();

        for row in &result.rows {
            let mut parts: Vec<String> = Vec::new();
            for (i, col) in columns.iter().enumerate() {
                let value = if i < row.len() {
                    value_to_string(&row[i])
                } else {
                    "null".to_string()
                };

                // Columns aliased `<something>_id` carry graph element ids used
                // to highlight nodes in the Cytoscape view; they are not shown.
                if col.ends_with("_id") {
                    if value != "null" && !value.is_empty() {
                        highlights.insert(value);
                    }
                } else {
                    parts.push(format!("{} = {}", col, value));
                }
            }
            if !parts.is_empty() {
                lines.push(parts.join(" | "));
            }
        }

        let text = if lines.is_empty() {
            "Query executed successfully. No results returned.".to_string()
        } else {
            lines.join("\n")
        };

        Ok(json!({
            "result": text,
            "highlights": highlights.into_iter().collect::<Vec<_>>(),
        }))
    }

    /// Collect the node names currently in the graph, grouped by label, so the
    /// natural-language layer can resolve entities regardless of language.
    fn entity_index(&mut self) -> Result<crate::nl::EntityIndex, Error> {
        let result = self.run(
            "MATCH (n) RETURN labels(n) AS labels, coalesce(n.name, n.title) AS name",
            None,
        )?;

        let mut index = crate::nl::EntityIndex::default();
        for row in &result.rows {
            if row.len() < 2 {
                continue;
            }
            let kind = value_labels(&row[0]).into_iter().next().unwrap_or_default();
            let name = value_to_string(&row[1]);
            if name.is_empty() || name == "null" {
                continue;
            }
            match kind.as_str() {
                "Employee" => index.employees.push(name),
                "Skill" => index.skills.push(name),
                "Department" => index.departments.push(name),
                "Position" => index.positions.push(name),
                "Project" => index.projects.push(name),
                _ => {}
            }
        }
        Ok(index)
    }

    // ------------------------------------------------------------------
    // Relationships (match-or-create via MERGE)
    // ------------------------------------------------------------------
    pub fn relate(
        &mut self,
        source_label: &str,
        source_id: &str,
        target_label: &str,
        target_id: &str,
        rel_type: &str,
        properties: Option<&serde_json::Map<String, JsonValue>>,
    ) -> Result<JsonValue, Error> {
        let mut props_map: BTreeMap<String, Value> = BTreeMap::new();
        if let Some(p) = properties {
            for (k, v) in p {
                props_map.insert(k.clone(), value_from_json(v));
            }
        }
        let query = format!(
            "MATCH (source:{source_label} {{id: $source_id}}), (target:{target_label} {{id: $target_id}}) MERGE (source)-[r:{rel_type}]->(target) SET r += $props"
        );
        let mut params = BTreeMap::new();
        params.insert("source_id".to_string(), Value::String(source_id.into()));
        params.insert("target_id".to_string(), Value::String(target_id.into()));
        params.insert("props".to_string(), Value::Map(Arc::new(props_map.into())));
        let result = self.run(&query, Some(params))?;
        let stats = &result.stats;
        let nodes_created = stats.nodes_created;
        let nodes_deleted = stats.nodes_deleted;
        let relationships_created = stats.relationships_created;
        let relationships_deleted = stats.relationships_deleted;
        let properties_set = stats.properties_set;
        Ok(json!({
            "source": source_id,
            "source_label": source_label,
            "target": target_id,
            "target_label": target_label,
            "type": rel_type,
            "counters": {
                "nodes_created": nodes_created,
                "nodes_deleted": nodes_deleted,
                "relationships_created": relationships_created,
                "relationships_deleted": relationships_deleted,
                "properties_set": properties_set,
            },
        }))
    }

    // ------------------------------------------------------------------
    // Node upsert (match-or-create, idempotent per id)
    // ------------------------------------------------------------------
    pub fn add_employee(&mut self, employee: &JsonValue) -> Result<(), Error> {
        let id = employee.get("id").and_then(|v| v.as_str());
        let id = id.map(str::trim).unwrap_or("");
        let name = employee.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let email = employee.get("email").and_then(|v| v.as_str());
        let hire_date = employee.get("hire_date").and_then(|v| v.as_str());
        let termination_date = employee.get("termination_date").and_then(|v| v.as_str());

        let mut params = BTreeMap::new();
        params.insert("id".to_string(), Value::String(id.into()));
        params.insert("name".to_string(), Value::String(name.into()));
        params.insert("email".to_string(), opt_value(email));
        params.insert("hire_date".to_string(), opt_value(hire_date));
        params.insert("termination_date".to_string(), opt_value(termination_date));

        let query = "MERGE (e:Employee {id: $id}) SET e.name = $name, e.email = $email, e.hire_date = $hire_date, e.termination_date = $termination_date";
        self.run(query, Some(params))?;
        Ok(())
    }

    pub fn add_skill(&mut self, skill: &JsonValue) -> Result<(), Error> {
        let id = skill.get("id").and_then(|v| v.as_str());
        let id = id.map(str::trim).unwrap_or("");
        let name = skill.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let description = skill.get("description").and_then(|v| v.as_str());
        let mut params = BTreeMap::new();
        params.insert("id".to_string(), Value::String(id.into()));
        params.insert("name".to_string(), Value::String(name.into()));
        params.insert("description".to_string(), opt_value(description));
        let query = "MERGE (s:Skill {id: $id}) SET s.name = $name, s.description = $description";
        self.run(query, Some(params))?;
        Ok(())
    }

    pub fn add_department(&mut self, department: &JsonValue) -> Result<(), Error> {
        let id = department.get("id").and_then(|v| v.as_str());
        let id = id.map(str::trim).unwrap_or("");
        let name = department.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let manager_id = department.get("manager_id").and_then(|v| v.as_str());
        let created_date = department.get("created_date").and_then(|v| v.as_str());
        let mut params = BTreeMap::new();
        params.insert("id".to_string(), Value::String(id.into()));
        params.insert("name".to_string(), Value::String(name.into()));
        params.insert("manager_id".to_string(), opt_value(manager_id));
        params.insert("created_date".to_string(), opt_value(created_date));
        let query = "MERGE (d:Department {id: $id}) SET d.name = $name, d.manager_id = $manager_id, d.created_date = $created_date";
        self.run(query, Some(params))?;
        Ok(())
    }

    pub fn add_position(&mut self, position: &JsonValue) -> Result<(), Error> {
        let id = position.get("id").and_then(|v| v.as_str());
        let id = id.map(str::trim).unwrap_or("");
        let title = position.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let department_id = position.get("department_id").and_then(|v| v.as_str());
        let level = position.get("level").and_then(|v| v.as_str());
        let start_date = position.get("start_date").and_then(|v| v.as_str());
        let end_date = position.get("end_date").and_then(|v| v.as_str());
        let mut params = BTreeMap::new();
        params.insert("id".to_string(), Value::String(id.into()));
        params.insert("title".to_string(), Value::String(title.into()));
        params.insert("department_id".to_string(), opt_value(department_id));
        params.insert("level".to_string(), opt_value(level));
        params.insert("start_date".to_string(), opt_value(start_date));
        params.insert("end_date".to_string(), opt_value(end_date));
        let query = "MERGE (p:Position {id: $id}) SET p.title = $title, p.department_id = $department_id, p.level = $level, p.start_date = $start_date, p.end_date = $end_date";
        self.run(query, Some(params))?;
        Ok(())
    }

    pub fn add_project(&mut self, project: &JsonValue) -> Result<(), Error> {
        let id = project.get("id").and_then(|v| v.as_str());
        let id = id.map(str::trim).unwrap_or("");
        let title = project.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let status = project.get("status").and_then(|v| v.as_str());
        let mut params = BTreeMap::new();
        params.insert("id".to_string(), Value::String(id.into()));
        params.insert("title".to_string(), Value::String(title.into()));
        params.insert("status".to_string(), opt_value(status));
        let query = "MERGE (pr:Project {id: $id}) SET pr.title = $title, pr.status = $status";
        self.run(query, Some(params))?;
        Ok(())
    }
}

// ----------------------------------------------------------------------
// Value helpers
// ----------------------------------------------------------------------
fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::String(s) => s.to_string(),
        Value::List(items) => {
            let parts: Vec<String> = items.iter().map(|i| value_to_string(i)).collect();
            format!("{:?}", parts)
        }
        Value::Map(m) => {
            let parts: Vec<String> = m
                .iter()
                .map(|(k, val)| format!("{} = {}", k, value_to_string(val)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        _ => "null".to_string(),
    }
}

#[allow(dead_code)]
fn value_to_json(v: &Value) -> JsonValue {
    match v {
        Value::Null => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Int(i) => JsonValue::from(*i),
        Value::Float(f) => JsonValue::from(*f),
        Value::String(s) => JsonValue::String(s.to_string()),
        Value::List(items) => {
            JsonValue::Array(items.iter().map(|i| value_to_json(i)).collect())
        }
        Value::Map(m) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in m.iter() {
                obj.insert(k.clone(), value_to_json(val));
            }
            JsonValue::Object(obj)
        }
        _ => JsonValue::Null,
    }
}

fn value_as_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(b.to_string()),
        Value::Int(i) => Some(i.to_string()),
        Value::Float(f) => Some(f.to_string()),
        Value::String(s) => Some(s.to_string()),
        _ => None,
    }
}

fn value_labels(v: &Value) -> Vec<String> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|i| value_as_string(i).unwrap_or_default())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn value_map(v: &Value) -> BTreeMap<String, Value> {
    match v {
        Value::Map(m) => m.iter().map(|(k, val)| (k.clone(), val.clone())).collect(),
        _ => BTreeMap::new(),
    }
}

fn opt_value(s: Option<&str>) -> Value {
    match s {
        Some(x) => Value::String(x.into()),
        None => Value::Null,
    }
}

fn value_from_json(v: &JsonValue) -> Value {
    match v {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(b) => Value::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Null
            }
        }
        JsonValue::String(s) => Value::String(s.as_str().into()),
        JsonValue::Array(arr) => Value::List(Arc::new(
            arr.iter()
                .map(|x| value_from_json(x))
                .collect::<Vec<Value>>(),
        )),
        JsonValue::Object(obj) => {
            let mut m = BTreeMap::new();
            for (k, val) in obj {
                m.insert(k.clone(), value_from_json(val));
            }
            Value::Map(Arc::new(m.into()))
        }
    }
}

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------
fn pseudo_random(seed: &str) -> f64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    let r = ((h >> 11) as f64) / ((1u64 << 53) as f64);
    r * 2.0 - 1.0
}

fn sample_graph() -> JsonValue {
    let mut nodes: Vec<JsonValue> = Vec::new();
    let mut edges: Vec<JsonValue> = Vec::new();

    let departments = [
        ("dept_1", "Engineering", "Department"),
        ("dept_2", "Human Resources", "Department"),
        ("dept_3", "Sales", "Department"),
        ("dept_4", "Marketing", "Department"),
        ("dept_5", "Finance", "Department"),
    ];
    for (nid, name, cat) in departments {
        nodes.push(json!({
            "id": nid,
            "label": name,
            "labels": [cat],
            "x": pseudo_random(nid),
            "y": pseudo_random(nid),
            "size": 3.0,
        }));
    }

    let positions = [
        ("pos_1", "CTO", "Position"),
        ("pos_2", "Senior Software Engineer", "Position"),
        ("pos_3", "Software Engineer", "Position"),
        ("pos_4", "Junior Developer", "Position"),
        ("pos_5", "HR Director", "Position"),
        ("pos_6", "HR Manager", "Position"),
        ("pos_7", "Sales Director", "Position"),
        ("pos_8", "Sales Manager", "Position"),
        ("pos_9", "Marketing Director", "Position"),
        ("pos_10", "CFO", "Position"),
        ("pos_11", "DevOps Engineer", "Position"),
        ("pos_12", "Data Scientist", "Position"),
        ("pos_13", "Security Engineer", "Position"),
    ];
    for (nid, title, cat) in positions {
        nodes.push(json!({
            "id": nid,
            "label": title,
            "labels": [cat],
            "x": pseudo_random(nid),
            "y": pseudo_random(nid),
            "size": 2.0,
        }));
    }

    let employees = [
        ("emp_1", "John Smith", "pos_1", "dept_1"),
        ("emp_2", "Sarah Johnson", "pos_2", "dept_1"),
        ("emp_3", "Michael Chen", "pos_3", "dept_1"),
        ("emp_4", "Emily Davis", "pos_4", "dept_1"),
        ("emp_5", "Kevin Rodriguez", "pos_12", "dept_1"),
        ("emp_6", "Jennifer Wilson", "pos_5", "dept_2"),
        ("emp_7", "Robert Brown", "pos_6", "dept_2"),
        ("emp_8", "David Martinez", "pos_7", "dept_3"),
        ("emp_9", "Lisa Anderson", "pos_8", "dept_3"),
        ("emp_10", "Christopher Lee", "pos_9", "dept_4"),
        ("emp_11", "Daniel Robinson", "pos_10", "dept_5"),
        ("emp_12", "Alex Turner", "pos_11", "dept_1"),
        ("emp_13", "Emma Wilson", "pos_13", "dept_1"),
        ("emp_14", "Olivia Bennett", "pos_3", "dept_1"),
        ("emp_15", "Liam Carter", "pos_2", "dept_1"),
        ("emp_16", "Sophia Nguyen", "pos_4", "dept_1"),
        ("emp_17", "Noah Patel", "pos_11", "dept_1"),
        ("emp_18", "Amelia Brooks", "pos_12", "dept_1"),
        ("emp_19", "Ethan Kim", "pos_13", "dept_1"),
        ("emp_20", "Isabella Rossi", "pos_3", "dept_1"),
        ("emp_21", "Mason Clarke", "pos_2", "dept_1"),
        ("emp_22", "Mia Fernandez", "pos_4", "dept_1"),
        ("emp_23", "Lucas Weber", "pos_11", "dept_1"),
        ("emp_24", "Charlotte Dubois", "pos_12", "dept_1"),
        ("emp_25", "Henry Walsh", "pos_13", "dept_1"),
        ("emp_26", "Harper Silva", "pos_3", "dept_1"),
        ("emp_27", "Benjamin Scott", "pos_2", "dept_1"),
        ("emp_28", "Evelyn Novak", "pos_4", "dept_1"),
        ("emp_29", "Alexander Petrov", "pos_11", "dept_1"),
        ("emp_30", "Abigail Murphy", "pos_12", "dept_1"),
        ("emp_31", "Sebastian Koch", "pos_13", "dept_1"),
        ("emp_32", "Ella Larsen", "pos_3", "dept_1"),
        ("emp_33", "Jack Thompson", "pos_2", "dept_1"),
        ("emp_34", "Scarlett Moreau", "pos_4", "dept_1"),
        ("emp_35", "Owen Fitzgerald", "pos_11", "dept_1"),
        ("emp_36", "Grace Okafor", "pos_12", "dept_1"),
        ("emp_37", "Daniel Suzuki", "pos_13", "dept_1"),
        ("emp_38", "Chloe Martin", "pos_3", "dept_1"),
        ("emp_39", "Matthew Evans", "pos_2", "dept_1"),
        ("emp_40", "Natalie Costa", "pos_4", "dept_1"),
        ("emp_41", "Samuel Wright", "pos_11", "dept_1"),
        ("emp_42", "Zoe Laurent", "pos_12", "dept_1"),
        ("emp_43", "Ryan Mitchell", "pos_13", "dept_1"),
        ("emp_44", "Lily Chen", "pos_3", "dept_1"),
        ("emp_45", "Nathan Reed", "pos_8", "dept_3"),
        ("emp_46", "Hannah Fischer", "pos_8", "dept_3"),
        ("emp_47", "Leo Romano", "pos_8", "dept_3"),
        ("emp_48", "Aria Kowalski", "pos_8", "dept_3"),
        ("emp_49", "Gabriel Santos", "pos_8", "dept_3"),
        ("emp_50", "Layla Haddad", "pos_8", "dept_3"),
        ("emp_51", "Isaac Meyer", "pos_8", "dept_3"),
        ("emp_52", "Nora Jensen", "pos_7", "dept_3"),
        ("emp_53", "Anthony Russo", "pos_7", "dept_3"),
        ("emp_54", "Stella Park", "pos_7", "dept_3"),
        ("emp_55", "Dylan Hayes", "pos_6", "dept_2"),
        ("emp_56", "Violet Grant", "pos_6", "dept_2"),
        ("emp_57", "Caleb Foster", "pos_6", "dept_2"),
        ("emp_58", "Aurora Bianchi", "pos_6", "dept_2"),
        ("emp_59", "Wyatt Cooper", "pos_6", "dept_2"),
        ("emp_60", "Maya Singh", "pos_6", "dept_2"),
        ("emp_61", "Julian Wagner", "pos_6", "dept_2"),
        ("emp_62", "Ruby Schneider", "pos_9", "dept_4"),
        ("emp_63", "Connor Blake", "pos_9", "dept_4"),
        ("emp_64", "Isla Fraser", "pos_10", "dept_5"),
    ];
    for (nid, name, pos_id, dept_id) in employees {
        nodes.push(json!({
            "id": nid,
            "label": name,
            "labels": ["Employee"],
            "x": pseudo_random(nid),
            "y": pseudo_random(nid),
            "size": 2.0,
        }));
        edges.push(json!({
            "id": format!("e_{}_works_in", nid),
            "source": nid,
            "target": dept_id,
            "label": "WORKS_IN",
        }));
        edges.push(json!({
            "id": format!("e_{}_has_position", nid),
            "source": nid,
            "target": pos_id,
            "label": "HAS_POSITION",
        }));
    }

    let skills = [
        ("skill_1", "Python"),
        ("skill_2", "JavaScript"),
        ("skill_3", "Java"),
        ("skill_4", "Go"),
        ("skill_5", "React"),
        ("skill_6", "Node.js"),
        ("skill_7", "AWS"),
        ("skill_8", "Kubernetes"),
        ("skill_9", "Docker"),
        ("skill_10", "Machine Learning"),
        ("skill_11", "Leadership"),
        ("skill_12", "Cybersecurity"),
        ("skill_13", "Digital Marketing"),
        ("skill_14", "Financial Planning"),
        ("skill_15", "Recruitment"),
    ];
    for (nid, name) in skills {
        nodes.push(json!({
            "id": nid,
            "label": name,
            "labels": ["Skill"],
            "x": pseudo_random(nid),
            "y": pseudo_random(nid),
            "size": 1.5,
        }));
    }

    let projects = [
        ("proj_1", "Cloud Migration"),
        ("proj_2", "AI Agent Pipeline"),
        ("proj_3", "Refonte SI"),
    ];
    for (nid, title) in projects {
        nodes.push(json!({
            "id": nid,
            "label": title,
            "labels": ["Project"],
            "x": pseudo_random(nid),
            "y": pseudo_random(nid),
            "size": 2.5,
        }));
    }

    let emp_skill_map = [
        ("emp_1", "skill_1"),
        ("emp_1", "skill_4"),
        ("emp_1", "skill_11"),
        ("emp_2", "skill_1"),
        ("emp_2", "skill_5"),
        ("emp_2", "skill_6"),
        ("emp_2", "skill_7"),
        ("emp_3", "skill_3"),
        ("emp_3", "skill_8"),
        ("emp_3", "skill_9"),
        ("emp_4", "skill_2"),
        ("emp_4", "skill_5"),
        ("emp_5", "skill_1"),
        ("emp_5", "skill_10"),
        ("emp_6", "skill_11"),
        ("emp_6", "skill_15"),
        ("emp_8", "skill_11"),
        ("emp_10", "skill_13"),
        ("emp_11", "skill_14"),
        ("emp_12", "skill_7"),
        ("emp_12", "skill_8"),
        ("emp_12", "skill_9"),
        ("emp_13", "skill_12"),
        ("emp_13", "skill_1"),
    ];
    for (eid, sid) in emp_skill_map {
        edges.push(json!({
            "id": format!("e_{}_skill_{}", eid, sid),
            "source": eid,
            "target": sid,
            "label": "PROFICIENT_IN",
        }));
    }

    let emp_proj_map = [
        ("emp_1", "proj_1"),
        ("emp_2", "proj_1"),
        ("emp_12", "proj_1"),
        ("emp_1", "proj_2"),
        ("emp_2", "proj_2"),
        ("emp_5", "proj_2"),
        ("emp_3", "proj_3"),
        ("emp_4", "proj_3"),
    ];
    for (eid, pid) in emp_proj_map {
        edges.push(json!({
            "id": format!("e_{}_{}", eid, pid),
            "source": eid,
            "target": pid,
            "label": "WORKS_ON",
        }));
    }

    let reports = [
        ("emp_2", "emp_1"),
        ("emp_3", "emp_1"),
        ("emp_4", "emp_1"),
        ("emp_5", "emp_1"),
        ("emp_7", "emp_6"),
        ("emp_9", "emp_8"),
    ];
    for (eid, mid) in reports {
        edges.push(json!({
            "id": format!("e_reports_{}_{}", eid, mid),
            "source": eid,
            "target": mid,
            "label": "REPORTS_TO",
        }));
    }

    json!({ "nodes": nodes, "edges": edges })
}
