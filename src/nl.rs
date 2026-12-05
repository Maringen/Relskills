//! Tiny natural-language → Cypher translator for the Query Chat panel.
//!
//! It is dependency-free and understands the question shapes the dashboard
//! advertises in English, French, Italian and German. Entity names (skills,
//! departments, positions, projects, employees) are resolved from an
//! [`EntityIndex`] built from the live graph, so the same question works in any
//! language as long as the entity itself is spelled as stored. Values taken
//! from the user are escaped for use inside a single-quoted Cypher string.
//!
//! Anything it cannot parse returns `None`; the caller answers with a localized
//! help message instead of a 500.

/// Entity names currently present in the graph, grouped by node label.
#[derive(Default)]
pub struct EntityIndex {
    pub employees: Vec<String>,
    pub skills: Vec<String>,
    pub departments: Vec<String>,
    pub positions: Vec<String>,
    pub projects: Vec<String>,
}

impl EntityIndex {
    fn entries(&self) -> [(&'static str, &Vec<String>); 5] {
        [
            ("Employee", &self.employees),
            ("Skill", &self.skills),
            ("Department", &self.departments),
            ("Position", &self.positions),
            ("Project", &self.projects),
        ]
    }

    /// Find the longest known entity name contained in `text`. When `allowed`
    /// is non-empty only those node labels are considered.
    fn find(&self, text: &str, allowed: &[&str]) -> Option<(&'static str, String)> {
        let lower = text.to_lowercase();
        let mut best: Option<(&'static str, String)> = None;

        for (kind, names) in self.entries() {
            if !allowed.is_empty() && !allowed.contains(&kind) {
                continue;
            }
            for name in names {
                let needle = name.to_lowercase();
                if needle.len() >= 2 && lower.contains(&needle) {
                    let better = match &best {
                        Some((_, current)) => name.len() > current.len(),
                        None => true,
                    };
                    if better {
                        best = Some((kind, name.clone()));
                    }
                }
            }
        }

        best
    }
}

/// Words that start a Cypher statement; used to auto-detect raw queries.
pub fn looks_like_cypher(input: &str) -> bool {
    let first = input
        .trim_start()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        first.as_str(),
        "MATCH"
            | "OPTIONAL"
            | "RETURN"
            | "CREATE"
            | "MERGE"
            | "WITH"
            | "UNWIND"
            | "CALL"
            | "DELETE"
            | "DETACH"
            | "SET"
            | "REMOVE"
            | "SHOW"
            | "EXPLAIN"
            | "PROFILE"
    )
}

/// Localized message shown when no question shape matched.
pub fn help_text(lang: &str) -> &'static str {
    match lang {
        "fr" => {
            "Je n'ai pas pu transformer cela en requête. Essayez par exemple :\n\
             • Qui connaît Python ?\n\
             • Qui est compétent en Python ?\n\
             • Montrez tous les employés de Engineering\n\
             • Qui travaille comme CTO ?\n\
             • Qui est le CTO ?\n\
             • Qui rend compte à John Smith ?\n\
             • Liste tous les employés / compétences / départements / positions / projets\n\
             Passez à l'onglet Cypher pour exécuter une requête directement."
        }
        "it" => {
            "Non sono riuscito a trasformarlo in una query. Prova domande come:\n\
             • Chi conosce Python?\n\
             • Chi è esperto in Python?\n\
             • Mostra tutti i dipendenti di Engineering\n\
             • Chi lavora come CTO?\n\
             • Chi è il CTO?\n\
             • Chi riporta a John Smith?\n\
             • Elenca tutti i dipendenti / competenze / dipartimenti / posizioni / progetti\n\
             Passa alla scheda Cypher per eseguire una query direttamente."
        }
        "de" => {
            "Ich konnte daraus keine Abfrage erstellen. Versuchen Sie zum Beispiel:\n\
             • Wer kennt Python?\n\
             • Wer ist in Python erfahren?\n\
             • Zeigen Sie mir alle Mitarbeiter in Engineering\n\
             • Wer arbeitet als CTO?\n\
             • Wer ist der CTO?\n\
             • Wer berichtet an John Smith?\n\
             • Alle Mitarbeiter / Fähigkeiten / Abteilungen / Positionen / Projekte auflisten\n\
             Wechseln Sie zum Cypher-Tab, um eine Abfrage direkt auszuführen."
        }
        _ => {
            "I couldn't turn that into a query. Try questions like:\n\
             • Who knows Python?\n\
             • Who is skilled in Python?\n\
             • Show me all employees in Engineering\n\
             • Who works as CTO?\n\
             • Who is the CTO?\n\
             • Who reports to John Smith?\n\
             • List all employees / skills / departments / positions / projects\n\
             Switch to the Cypher tab to run a query directly."
        }
    }
}

/// Translate `input` into a Cypher statement, or `None` if it is not understood.
pub fn to_cypher(input: &str, entities: &EntityIndex) -> Option<String> {
    let text = clean(input);
    if text.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();

    // ---- Reporting: "who reports to X" (the entity is the manager)
    if has_any(
        &lower,
        &[
            "reports to",
            "report to",
            "rend compte",
            "rapporte à",
            "rapporte a",
            "riporta a",
            "berichtet an",
            "chef de",
            "capo di",
            "vorgesetzte",
        ],
    ) {
        if let Some(name) = resolve(
            &text,
            entities,
            &["Employee"],
            &[
                "reports to",
                "report to",
                "rend compte à",
                "rend compte a",
                "rapporte à",
                "rapporte a",
                "riporta a",
                "berichtet an",
                "chef de",
                "capo di",
            ],
        ) {
            return Some(format!(
                "MATCH (e:Employee)-[r]->(m:Employee)\n\
                 WHERE toLower(coalesce(m.name, '')) = toLower('{0}') \
                 OR toLower(coalesce(m.id, '')) = toLower('{0}')\n\
                 RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
                 elementId(m) AS manager_id, m.name AS reports_to",
                esc(&name)
            ));
        }
    }

    // ---- Positions: "who works as X", "position of X"
    if has_any(
        &lower,
        &[
            "works as",
            "work as",
            "working as",
            "position",
            "poste",
            "posizione",
            "stelle",
            "rolle",
            "rôle",
            "travaille comme",
            "travail comme",
            "lavora come",
            "arbeitet als",
            "role of",
            "rôle de",
        ],
    ) {
        if let Some(name) = resolve(
            &text,
            entities,
            &["Position"],
            &[
                "works as",
                "work as",
                "working as",
                "position of",
                "role of",
                "rôle de",
                "travaille comme",
                "travail comme",
                "lavora come",
                "arbeitet als",
            ],
        ) {
            return Some(position_query(&name));
        }
    }

    // ---- Projects: "who works on X"
    if has_any(
        &lower,
        &[
            "works on",
            "work on",
            "working on",
            "project",
            "projet",
            "progetto",
            "projekt",
            "travaille sur",
            "lavora su",
            "arbeitet an",
        ],
    ) {
        if let Some(name) = resolve(
            &text,
            entities,
            &["Project"],
            &[
                "works on",
                "work on",
                "working on",
                "travaille sur",
                "lavora su",
                "arbeitet an",
            ],
        ) {
            return Some(project_query(&name));
        }
    }

    // ---- Skills: "who knows X", "who is skilled in X", "wer kennt X"
    if has_any(
        &lower,
        &[
            "skill",
            "skilled",
            "proficient",
            "expert",
            "experience",
            "expérience",
            "erfahrung",
            "esperienza",
            "competenc",
            "compétenc",
            "compétent",
            "compétente",
            "competent",
            "competenza",
            "competenze",
            "fähigkeit",
            "fähigkeiten",
            "fähig",
            "knows",
            "know ",
            "conna",
            "maîtrise",
            "maitrise",
            "kennt",
            "kennen",
            "conosc",
            "esperto",
            "esperta",
            "erfahren",
        ],
    ) {
        if let Some(name) = resolve(
            &text,
            entities,
            &["Skill"],
            &[
                "skilled in",
                "proficient in",
                "expert in",
                "experience with",
                "experience in",
                "familiar with",
                "good at",
                "can use",
                "knows",
                "know how to",
                "know ",
                "compétent en",
                "compétente en",
                "compétent dans",
                "competent in",
                "expert en",
                "experte en",
                "expérience avec",
                "expérience en",
                "connaît",
                "connait",
                "connaissent",
                "maîtrise",
                "maitrise",
                "sait utiliser",
                "compétences en",
                "compétence en",
                "esperto in",
                "esperta in",
                "competente in",
                "conosce",
                "conoscono",
                "conoscenza di",
                "esperienza con",
                "esperienza in",
                "sa usare",
                "competenze in",
                "competenza in",
                "erfahren in",
                "kenntnisse in",
                "erfahrung mit",
                "erfahrung in",
                "spezialisiert auf",
                "kompetent in",
                "kennt",
                "kennen",
                "fähigkeiten in",
            ],
        ) {
            return Some(skill_query(&name));
        }
    }

    // ---- Departments: "employees in X", "who works in X", "X department"
    let employee_words = &[
        "employee",
        "employé",
        "employe",
        "dipendente",
        "dipendenti",
        "mitarbeiter",
        "collaborateur",
        "staff",
        "people",
        "person",
        "qui",
        "chi",
        "wer",
    ];
    let prepositions = &[
        " in ",
        " dans ",
        " de ",
        " du ",
        " des ",
        " d'",
        " di ",
        " del ",
        " della ",
        " dell'",
        " bei ",
        " au ",
        " aux ",
        " nel ",
        " nella ",
    ];
    let dept_keywords = &[
        "department",
        "département",
        "departement",
        "dipartimento",
        "abteilung",
        "works in",
        "work in",
        "travaille dans",
        "travaille au",
        "lavora in",
        "lavora nel",
        "arbeitet in",
        "arbeitet bei",
        "équipe",
        "team",
        "squadra",
    ];
    let dept_entity = entities.find(&text, &["Department"]).is_some();
    if has_any(&lower, dept_keywords)
        || (dept_entity && has_any(&lower, employee_words))
        || (has_any(&lower, employee_words)
            && prepositions.iter().any(|p| lower.contains(*p)))
    {
        let mut triggers: Vec<&str> = vec![
            "works in the",
            "work in the",
            "working in the",
            "works in",
            "work in",
            "working in",
            "travaille dans",
            "travaille au",
            "lavora in",
            "lavora nel",
            "arbeitet in",
            "arbeitet bei",
        ];
        triggers.extend_from_slice(prepositions);
        if let Some(name) = resolve(&text, entities, &["Department"], &triggers) {
            return Some(department_query(&name));
        }
    }

    // ---- Counts
    if has_any(
        &lower,
        &[
            "how many",
            "combien",
            "quanti",
            "quante",
            "wie viele",
            "number of",
            "nombre de",
            "numero di",
            "anzahl",
        ],
    ) {
        if let Some(kind) = category_label(&lower) {
            return Some(count_query(kind));
        }
    }

    // ---- Listings
    if is_listing(&lower) {
        if let Some(kind) = category_label(&lower) {
            return Some(list_query(kind));
        }
    }

    // ---- "who is X?" across names and titles
    if has_any(
        &lower,
        &[
            "who is", "who's", "qui est", "qui sont", "chi è", "chi e", "wer ist", "wer sind",
        ],
    ) {
        if let Some((kind, name)) = entities.find(&text, &[]) {
            return Some(who_is_query(&name, kind));
        }
        if let Some(name) = target_after(
            &text,
            &[
                "who is the ",
                "who is our ",
                "who's the ",
                "who's our ",
                "who is ",
                "who's ",
                "qui est le ",
                "qui est la ",
                "qui est notre ",
                "qui est ",
                "chi è il ",
                "chi è la ",
                "chi è ",
                "wer ist der ",
                "wer ist die ",
                "wer ist das ",
                "wer ist unser ",
                "wer ist ",
            ],
        ) {
            return Some(generic_query(&name));
        }
    }

    // ---- No explicit intent: infer from a known entity in the question
    if let Some((kind, name)) = entities.find(&text, &[]) {
        return Some(match kind {
            "Skill" => skill_query(&name),
            "Department" => department_query(&name),
            "Position" => position_query(&name),
            "Project" => project_query(&name),
            "Employee" => generic_query(&name),
            _ => return None,
        });
    }

    None
}

fn skill_query(name: &str) -> String {
    let v = esc(name);
    format!(
        "MATCH (e:Employee)-[r]->(s:Skill)\n\
         WHERE toLower(coalesce(s.name, '')) = toLower('{v}') \
         OR toLower(coalesce(s.id, '')) = toLower('{v}')\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(s) AS skill_id, s.name AS skill"
    )
}

fn department_query(name: &str) -> String {
    let v = esc(name);
    format!(
        "MATCH (e:Employee)-[r]->(d:Department)\n\
         WHERE toLower(coalesce(d.name, '')) = toLower('{v}') \
         OR toLower(coalesce(d.id, '')) = toLower('{v}')\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(d) AS department_id, d.name AS department"
    )
}

fn position_query(name: &str) -> String {
    let v = esc(name);
    format!(
        "MATCH (e:Employee)-[r]->(p:Position)\n\
         WHERE toLower(coalesce(p.title, '')) = toLower('{v}') \
         OR toLower(coalesce(p.name, '')) = toLower('{v}') \
         OR toLower(coalesce(p.id, '')) = toLower('{v}')\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(p) AS position_id, coalesce(p.title, p.name) AS position"
    )
}

fn project_query(name: &str) -> String {
    let v = esc(name);
    format!(
        "MATCH (e:Employee)-[r]->(pr:Project)\n\
         WHERE toLower(coalesce(pr.title, '')) = toLower('{v}') \
         OR toLower(coalesce(pr.name, '')) = toLower('{v}') \
         OR toLower(coalesce(pr.id, '')) = toLower('{v}')\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(pr) AS project_id, coalesce(pr.title, pr.name) AS project"
    )
}

fn generic_query(name: &str) -> String {
    let v = esc(name);
    format!(
        "MATCH (n)\n\
         WHERE toLower(coalesce(n.name, '')) = toLower('{v}') \
         OR toLower(coalesce(n.title, '')) = toLower('{v}')\n\
         RETURN elementId(n) AS node_id, labels(n) AS labels, coalesce(n.name, n.title) AS node"
    )
}

/// "Who is X?" — the node itself plus the people connected to it (the person
/// holding a position, the people with a skill, members of a department, …).
fn who_is_query(name: &str, kind: &str) -> String {
    if kind == "Employee" {
        return generic_query(name);
    }
    let v = esc(name);
    format!(
        "MATCH (n)\n\
         WHERE toLower(coalesce(n.name, '')) = toLower('{v}') \
         OR toLower(coalesce(n.title, '')) = toLower('{v}')\n\
         OPTIONAL MATCH (e:Employee)-[r]->(n)\n\
         RETURN elementId(n) AS node_id, labels(n) AS labels, coalesce(n.name, n.title) AS node, \
         elementId(e) AS employee_id, e.name AS employee"
    )
}

fn list_query(kind: &str) -> String {
    match kind {
        "Skill" => "MATCH (s:Skill) RETURN elementId(s) AS skill_id, s.name AS skill".to_string(),
        "Department" => {
            "MATCH (d:Department) RETURN elementId(d) AS department_id, d.name AS department"
                .to_string()
        }
        "Position" => "MATCH (p:Position) RETURN elementId(p) AS position_id, \
                       coalesce(p.title, p.name) AS position"
            .to_string(),
        "Project" => "MATCH (pr:Project) RETURN elementId(pr) AS project_id, \
                      coalesce(pr.title, pr.name) AS project"
            .to_string(),
        _ => "MATCH (e:Employee) RETURN elementId(e) AS employee_id, e.name AS employee"
            .to_string(),
    }
}

fn count_query(kind: &str) -> String {
    match kind {
        "Skill" => "MATCH (s:Skill) RETURN count(s) AS skills".to_string(),
        "Department" => "MATCH (d:Department) RETURN count(d) AS departments".to_string(),
        "Position" => "MATCH (p:Position) RETURN count(p) AS positions".to_string(),
        "Project" => "MATCH (pr:Project) RETURN count(pr) AS projects".to_string(),
        _ => "MATCH (e:Employee) RETURN count(e) AS employees".to_string(),
    }
}

fn category_label(lower: &str) -> Option<&'static str> {
    if has_any(
        lower,
        &[
            "employee",
            "employé",
            "employe",
            "dipendente",
            "dipendenti",
            "mitarbeiter",
            "collaborateur",
        ],
    ) {
        return Some("Employee");
    }
    if has_any(
        lower,
        &[
            "skill",
            "compétenc",
            "competenc",
            "competenza",
            "competenze",
            "fähigkeit",
            "fähigkeiten",
        ],
    ) {
        return Some("Skill");
    }
    if has_any(
        lower,
        &[
            "department",
            "département",
            "departement",
            "dipartimento",
            "abteilung",
        ],
    ) {
        return Some("Department");
    }
    if has_any(lower, &["position", "poste", "posizione", "stelle", "rolle", "rôle"]) {
        return Some("Position");
    }
    if has_any(lower, &["project", "projet", "progetto", "projekt"]) {
        return Some("Project");
    }
    None
}

fn is_listing(lower: &str) -> bool {
    has_any(
        lower,
        &[
            "list ",
            "liste ",
            "lister",
            "elenca",
            "elencare",
            "auflisten",
            "show ",
            "montre",
            "montrer",
            "mostra",
            "mostrare",
            "zeig",
            "affiche",
            "all ",
            "alle ",
            "tous les",
            "toutes les",
            "tutti i",
            "tutte le",
            "tutte ",
        ],
    ) || lower.starts_with("employees")
        || lower.starts_with("skills")
        || lower.starts_with("departments")
        || lower.starts_with("positions")
        || lower.starts_with("projects")
        || lower.starts_with("employés")
        || lower.starts_with("dipendenti")
        || lower.starts_with("mitarbeiter")
}

/// Resolve an entity name: first by matching a known graph entity, then by the
/// text following a language-specific trigger.
fn resolve(
    text: &str,
    entities: &EntityIndex,
    allowed: &[&str],
    triggers: &[&str],
) -> Option<String> {
    if let Some((_, name)) = entities.find(text, allowed) {
        return Some(name);
    }
    target_after(text, triggers)
}

fn has_any(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|w| lower.contains(*w))
}

/// Collapse whitespace and strip trailing sentence punctuation.
fn clean(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['?', '!', ';', '.', ','])
        .trim()
        .to_string()
}

/// Return the text following the first matching trigger.
fn after<'a>(text: &'a str, needle: &str) -> Option<&'a str> {
    let lower = text.to_lowercase();
    let idx = lower.find(needle)?;
    Some(&text[idx + needle.len()..])
}

/// Try each trigger in order, returning the cleaned remainder.
fn target_after(text: &str, triggers: &[&str]) -> Option<String> {
    for trigger in triggers {
        if let Some(rest) = after(text, trigger) {
            let target = strip_target(rest);
            if !target.is_empty() {
                return Some(target);
            }
        }
    }
    None
}

/// Trim punctuation, surrounding quotes and leading articles (all four
/// supported languages).
fn strip_target(raw: &str) -> String {
    let mut s = raw.trim();
    s = s.trim_start_matches(|c: char| {
        c == ':' || c == ',' || c == '\'' || c == '"' || c.is_whitespace()
    });
    s = s.trim_end_matches(|c: char| {
        c.is_whitespace()
            || c == '?'
            || c == '!'
            || c == '.'
            || c == ','
            || c == ';'
            || c == '\''
            || c == '"'
    });

    for article in [
        "the ", "a ", "an ", "about ", "any ", "all ", "l'", "le ", "la ", "les ", "il ", "lo ",
        "gli ", "der ", "die ", "das ", "den ", "dem ",
    ] {
        if let Some(head) = s.get(..article.len()) {
            if head.eq_ignore_ascii_case(article) {
                s = &s[article.len()..];
                break;
            }
        }
    }

    s.trim().to_string()
}

/// Escape a value for safe use inside a single-quoted Cypher string literal.
fn esc(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "\\'")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> EntityIndex {
        EntityIndex::default()
    }

    fn seeded() -> EntityIndex {
        EntityIndex {
            employees: vec!["John Smith".into()],
            skills: vec!["Python".into(), "Machine Learning".into()],
            departments: vec!["Engineering".into()],
            positions: vec!["CTO".into()],
            projects: vec!["Cloud Migration".into()],
        }
    }

    #[test]
    fn detects_raw_cypher() {
        assert!(looks_like_cypher("MATCH (n) RETURN n"));
        assert!(looks_like_cypher("  create (n) "));
        assert!(!looks_like_cypher("who knows Python?"));
    }

    #[test]
    fn translates_english_skill_question() {
        let cypher = to_cypher("who knows Python ?", &empty()).unwrap();
        assert!(cypher.contains("Skill"));
        assert!(cypher.contains("toLower('Python')"));
    }

    #[test]
    fn translates_french_skill_question() {
        let cypher = to_cypher("Qui connaît Python ?", &seeded()).unwrap();
        assert!(cypher.contains("Skill"));
        assert!(cypher.contains("toLower('Python')"));
    }

    #[test]
    fn translates_french_competent_question() {
        let cypher = to_cypher("Qui est compétent en Python ?", &seeded()).unwrap();
        assert!(cypher.contains("Skill"));
        assert!(cypher.contains("employee"));
        assert!(cypher.contains("toLower('Python')"));
    }

    #[test]
    fn translates_french_department_question() {
        let cypher = to_cypher("Montrez tous les employés de l'Engineering", &seeded()).unwrap();
        assert!(cypher.contains("Department"));
        assert!(cypher.contains("toLower('Engineering')"));
    }

    #[test]
    fn translates_italian_skill_question() {
        let cypher = to_cypher("Chi è esperto in Python?", &seeded()).unwrap();
        assert!(cypher.contains("Skill"));
        assert!(cypher.contains("toLower('Python')"));
    }

    #[test]
    fn translates_italian_department_question() {
        let cypher = to_cypher("Mostra tutti i dipendenti di Engineering", &seeded()).unwrap();
        assert!(cypher.contains("Department"));
        assert!(cypher.contains("toLower('Engineering')"));
    }

    #[test]
    fn translates_german_skill_question() {
        let cypher = to_cypher("Wer ist in Python erfahren?", &seeded()).unwrap();
        assert!(cypher.contains("Skill"));
        assert!(cypher.contains("toLower('Python')"));
    }

    #[test]
    fn translates_german_department_question() {
        let cypher = to_cypher("Zeigen Sie mir alle Mitarbeiter in Engineering", &seeded()).unwrap();
        assert!(cypher.contains("Department"));
        assert!(cypher.contains("toLower('Engineering')"));
    }

    #[test]
    fn translates_german_position_question() {
        let cypher = to_cypher("Wer arbeitet als CTO?", &seeded()).unwrap();
        assert!(cypher.contains("Position"));
        assert!(cypher.contains("toLower('CTO')"));
    }

    #[test]
    fn translates_english_department_question() {
        let cypher = to_cypher("Show me all employees in Engineering", &empty()).unwrap();
        assert!(cypher.contains("Department"));
        assert!(cypher.contains("toLower('Engineering')"));
    }

    #[test]
    fn translates_reporting_question() {
        let cypher = to_cypher("Qui rend compte à John Smith ?", &seeded()).unwrap();
        assert!(cypher.contains("reports_to"));
        assert!(cypher.contains("toLower('John Smith')"));
    }

    #[test]
    fn who_is_query_includes_connected_people() {
        // "Who is the CTO?" must return the position node *and* the person
        // holding it, so the graph highlight includes the matching person.
        let cypher = to_cypher("Who is the CTO?", &seeded()).unwrap();
        assert!(cypher.contains("OPTIONAL MATCH"));
        assert!(cypher.contains("elementId(n) AS node_id"));
        assert!(cypher.contains("elementId(e) AS employee_id"));
        assert!(cypher.contains("toLower('CTO')"));
    }

    #[test]
    fn escapes_quotes() {
        let cypher = to_cypher("who knows O'Brien", &empty()).unwrap();
        assert!(cypher.contains("O\\'Brien"));
    }

    #[test]
    fn unknown_returns_none() {
        assert!(to_cypher("what is the meaning of life", &empty()).is_none());
    }

    #[test]
    fn help_is_localized() {
        assert!(help_text("fr").contains("Essayez"));
        assert!(help_text("it").contains("Prova"));
        assert!(help_text("de").contains("Versuchen"));
        assert!(help_text("en").contains("Try"));
    }
}
