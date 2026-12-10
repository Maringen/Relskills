//! Natural-language → Cypher translator for the Query Chat panel.
//!
//! A question is parsed into an [`Intent`] plus resolved entity slots, then
//! rendered as a parameterised Cypher query. Entity values are bound as query
//! parameters, never interpolated.
//!
//! When a question asks for a filter the graph cannot answer (years, salary,
//! location) or names more than one entity where one is required, the
//! translator returns a [`Clarification`] instead of silently answering a
//! different question. Anything else it cannot parse returns
//! [`Translation::Help`]; the caller shows a localized help message.

use std::collections::BTreeMap;

// ----------------------------------------------------------------------
// Entity index and slots
// ----------------------------------------------------------------------

/// Entity names currently present in the graph, grouped by node label.
#[derive(Default)]
pub struct EntityIndex {
    pub employees: Vec<String>,
    pub skills: Vec<String>,
    pub departments: Vec<String>,
    pub positions: Vec<String>,
    pub projects: Vec<String>,
}

/// A node name resolved from the question, together with its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityRef {
    pub kind: &'static str,
    pub name: String,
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

    /// All known names contained in `text` as whole words, longest first.
    ///
    /// Matching is case- and accent-insensitive, accepts uppercase acronyms
    /// ("HR" → "Human Resources") and falls back to a one-edit typo match for
    /// single-word names of at least five characters.
    fn find_all(&self, text: &str, allowed: &[&str]) -> Vec<EntityRef> {
        let folded = fold_latin(text);
        let mut matches: Vec<EntityRef> = Vec::new();

        for (kind, names) in self.entries() {
            if !allowed.is_empty() && !allowed.contains(&kind) {
                continue;
            }
            for name in names {
                let needle = fold_latin(name);
                if needle.chars().count() >= 2 && contains_word(&folded, &needle) {
                    matches.push(EntityRef {
                        kind,
                        name: name.clone(),
                    });
                } else if let Some(initials) = acronym(text, name) {
                    // Only all-caps acronyms count: lowercase initials collide
                    // with ordinary words ("me" → Matthew Evans, "of" → Owen
                    // Fitzgerald) and hijack the question.
                    if contains_word(text, &initials) {
                        matches.push(EntityRef {
                            kind,
                            name: name.clone(),
                        });
                    }
                }
            }
        }

        // "Senior Software Engineer" must win over "Software Engineer".
        matches.sort_by_key(|candidate| std::cmp::Reverse(fold_latin(&candidate.name).len()));
        let mut kept: Vec<EntityRef> = Vec::new();
        for candidate in matches {
            let folded = fold_latin(&candidate.name);
            let shadowed = kept.iter().any(|other| {
                other.kind == candidate.kind && contains_word(&fold_latin(&other.name), &folded)
            });
            if !shadowed {
                kept.push(candidate);
            }
        }
        kept.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        kept.dedup();

        if kept.is_empty() {
            if let Some(best) = self.fuzzy_match(&folded, allowed) {
                kept.push(best);
            }
        }
        kept
    }

    fn fuzzy_match(&self, folded: &str, allowed: &[&str]) -> Option<EntityRef> {
        let tokens: Vec<&str> = folded
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.chars().count() >= 5)
            .collect();
        if tokens.is_empty() {
            return None;
        }

        let mut best: Option<(usize, EntityRef)> = None;
        for (kind, names) in self.entries() {
            if !allowed.is_empty() && !allowed.contains(&kind) {
                continue;
            }
            for name in names {
                let needle = fold_latin(name);
                // Multi-word names are too easy to confuse; only fix typos in
                // short, distinctive single-word entities such as "Pythom".
                if needle.contains(' ') || needle.chars().count() < 5 {
                    continue;
                }
                for token in &tokens {
                    let distance = levenshtein(token, &needle);
                    if distance <= 1 && best.as_ref().is_none_or(|(d, _)| distance < *d) {
                        best = Some((
                            distance,
                            EntityRef {
                                kind,
                                name: name.clone(),
                            },
                        ));
                    }
                }
            }
        }
        best.map(|(_, entity)| entity)
    }
}

// ----------------------------------------------------------------------
// Translation result
// ----------------------------------------------------------------------

/// A generated query plus the values bound to its `$name`-style parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NaturalQuery {
    pub cypher: String,
    pub params: BTreeMap<String, String>,
}

impl NaturalQuery {
    fn new(cypher: String) -> Self {
        Self {
            cypher,
            params: BTreeMap::new(),
        }
    }

    fn bind(mut self, key: &str, value: &str) -> Self {
        self.params.insert(key.to_string(), value.to_string());
        self
    }
}

/// What the Query Chat should do with an input.
#[derive(Debug, PartialEq, Eq)]
pub enum Translation {
    Query(NaturalQuery),
    Clarify(Clarification),
    Help,
}

/// A question the translator understood but refuses to answer as asked.
#[derive(Debug, PartialEq, Eq)]
pub enum Clarification {
    UnsupportedFilter(Unsupported),
    MultipleMatches(Vec<String>),
    UnsupportedCombination,
    UnsupportedReporting,
}

/// Filters the graph cannot answer yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsupported {
    Date,
    Salary,
    Location,
    Other,
}

// ----------------------------------------------------------------------
// Keyword tables
// ----------------------------------------------------------------------

const COUNT_WORDS: &[&str] = &[
    "how many",
    "combien",
    "quanti",
    "quante",
    "wie viele",
    "number of",
    "nombre de",
    "numero di",
    "anzahl",
];

const EMPLOYEE_NOUNS: &[&str] = &[
    "employee",
    "employé",
    "employe",
    "dipendente",
    "dipendenti",
    "mitarbeiter",
    "collaborateur",
    "people",
    "person",
    "personne",
    "staff",
    "headcount",
];

const REPORTING_WORDS: &[&str] = &[
    "reports to",
    "report to",
    "rend compte",
    "rapporte à",
    "rapporte a",
    "riporta a",
    "berichtet an",
    "chef de",
    "capo di",
];

const MANAGER_WORDS: &[&str] = &[
    "manager",
    "managers",
    "supervisor",
    "superviseur",
    "vorgesetzte",
    "vorgesetzter",
    "responsabile",
];

const MANAGE_WORDS: &[&str] = &[
    "manage",
    "manages",
    "managed",
    "direct reports",
    "encadre",
    "dirige",
    "leitet",
    "gestisce",
];

const EMPLOYEE_WORDS: &[&str] = &[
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
    "who",
];

const WHO_IS_WORDS: &[&str] = &[
    "who is", "who's", "qui est", "qui sont", "chi è", "chi e", "wer ist", "wer sind",
];

const ABOUT_WORDS: &[&str] = &[
    "tell me about",
    "info about",
    "information about",
    "parle-moi de",
    "informations sur",
    "parlami di",
    "erzähl mir von",
    "erzahlen sie mir von",
];

const SKILL_WORDS: &[&str] = &[
    "skill",
    "skilled",
    "proficient",
    "expert",
    "knows",
    "know ",
    "compétenc",
    "competenc",
    "competenze",
    "competenza",
    "compétent",
    "competent",
    "compétente",
    "fähigkeit",
    "fähigkeiten",
    "fähig",
    "conna",
    "maîtrise",
    "maitrise",
    "kennt",
    "kennen",
    "conosc",
    "esperto",
    "esperta",
    "erfahren",
    "esperienza",
    "erfahrung",
];

const POSITION_WORDS: &[&str] = &[
    "position",
    "poste",
    "posizione",
    "stelle",
    "rolle",
    "rôle",
    "role",
    "job title",
    "titre",
    "titolo",
    "works as",
    "work as",
    "working as",
    "travaille comme",
    "lavora come",
    "arbeitet als",
];

const PROJECT_WORDS: &[&str] = &[
    "project",
    "projet",
    "progetto",
    "projekt",
    "works on",
    "work on",
    "working on",
    "travaille sur",
    "lavora su",
    "arbeitet an",
];

const DEPARTMENT_WORDS: &[&str] = &[
    "department",
    "département",
    "departement",
    "dipartimento",
    "abteilung",
    "équipe",
    "equipe",
    "team",
    "squadra",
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

const ROLE_STEMS: &[(&str, &str)] = &[
    ("engineer", "engineer"),
    ("ingénieur", "engineer"),
    ("ingenieur", "engineer"),
    ("ingegner", "engineer"),
    ("developer", "developer"),
    ("développeur", "developer"),
    ("developpeur", "developer"),
    ("entwickler", "developer"),
    ("sviluppatore", "developer"),
    ("scientist", "scientist"),
    ("wissenschaftler", "scientist"),
    ("manager", "manager"),
    ("director", "director"),
    ("directeur", "director"),
    ("direttore", "director"),
    ("leiter", "director"),
    ("recruiter", "hr"),
    ("accountant", "finance"),
    ("analyst", "analyst"),
    ("designer", "designer"),
];

// ----------------------------------------------------------------------
// Translation
// ----------------------------------------------------------------------

/// Translate `input` into a query, a clarification, or help.
pub fn translate(input: &str, entities: &EntityIndex) -> Translation {
    let text = clean(input);
    if text.is_empty() {
        return Translation::Help;
    }
    let lower = text.to_lowercase();
    let found = entities.find_all(&text, &[]);

    // Never drop a filter we cannot express: that turns "employees hired in
    // 2024" into a confident count of all employees.
    if let Some(reason) = detect_unsupported(&lower) {
        return Translation::Clarify(Clarification::UnsupportedFilter(reason));
    }

    // Counts come first: "how many employees are in Engineering?" is a number
    // question even though the listing branches would match it.
    if has_any(&lower, COUNT_WORDS) {
        return count_intent(&lower, &found);
    }

    if let Some(translation) = reporting_intent(&lower, &found) {
        return translation;
    }

    // Reverse lookups: "what skills does X have", "which department does X
    // work in", "who is X's manager". These used to fall through to a listing
    // or to a generic node query, answering a different question.
    match single(&found, "Employee") {
        Ok(Some(employee)) => {
            if let Some(aspect) = profile_aspect(&lower) {
                return Translation::Query(profile_query(&employee.name, aspect));
            }
        }
        Err(clarification) => {
            if profile_aspect(&lower).is_some() {
                return Translation::Clarify(clarification);
            }
        }
        Ok(None) => {}
    }

    if let Some(translation) = entity_listing(&lower, &text, &found) {
        return translation;
    }

    if is_listing(&lower) {
        if let Some(target) = listing_target(&lower) {
            if !found.is_empty() {
                // "List all skills in Engineering" needs a filter we cannot
                // combine yet; do not answer with all skills instead.
                return Translation::Clarify(Clarification::UnsupportedCombination);
            }
            return Translation::Query(list_all(&target));
        }
    }

    if has_any(&lower, WHO_IS_WORDS) || has_any(&lower, ABOUT_WORDS) {
        match unique(&found) {
            Ok(Some(entity)) => return Translation::Query(who_is_query(entity)),
            Err(clarification) => return Translation::Clarify(clarification),
            Ok(None) => {
                if let Some(name) = target_after(&text, who_is_triggers()) {
                    return Translation::Query(generic_query(&name));
                }
            }
        }
    }

    match unique(&found) {
        Ok(Some(entity)) if entity.kind == "Employee" => {
            Translation::Query(generic_query(&entity.name))
        }
        Ok(Some(entity)) => Translation::Query(who_is_query(entity)),
        Err(clarification) => Translation::Clarify(clarification),
        Ok(None) => Translation::Help,
    }
}

// ----------------------------------------------------------------------
// Intent classification
// ----------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Employee,
    Skill,
    Department,
    Position,
    Project,
    Role(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aspect {
    Department,
    Position,
    Skills,
    Projects,
}

fn count_intent(lower: &str, found: &[EntityRef]) -> Translation {
    if let Some(translation) = count_reporting(lower, found) {
        return translation;
    }
    let target = count_target(lower);
    match unique(found) {
        Ok(Some(scope)) => match count_scoped(&target, scope) {
            Some(query) => Translation::Query(query),
            None => Translation::Clarify(Clarification::UnsupportedCombination),
        },
        Err(clarification) => Translation::Clarify(clarification),
        Ok(None) => Translation::Query(count_all(&target)),
    }
}

fn count_reporting(lower: &str, found: &[EntityRef]) -> Option<Translation> {
    let employee = single(found, "Employee").ok().flatten()?;
    if has_any(lower, REPORTING_WORDS) {
        if is_reverse_reporting(lower) {
            return Some(Translation::Query(count_manager_of(&employee.name)));
        }
        return Some(Translation::Query(count_reports_to(&employee.name)));
    }
    if has_word(lower, MANAGE_WORDS) {
        return Some(Translation::Query(count_reports_to(&employee.name)));
    }
    None
}

fn reporting_intent(lower: &str, found: &[EntityRef]) -> Option<Translation> {
    let reports = has_any(lower, REPORTING_WORDS) || has_any(lower, MANAGER_WORDS);
    let manages = has_word(lower, MANAGE_WORDS);
    if !reports && !manages {
        return None;
    }

    let employee = match single(found, "Employee") {
        Ok(Some(employee)) => employee,
        Err(clarification) => return Some(Translation::Clarify(clarification)),
        Ok(None) if found.is_empty() => return None,
        // "Who is the manager of Engineering?" - the graph stores reporting
        // lines between employees only, so listing the whole department would
        // answer a different question.
        Ok(None) => return Some(Translation::Clarify(Clarification::UnsupportedReporting)),
    };

    let reverse = is_reverse_reporting(lower)
        || (manages && !reports && !lower.contains("does ") && !lower.contains("do "));
    if reverse {
        Some(Translation::Query(manager_of(&employee.name)))
    } else {
        Some(Translation::Query(reports_to(&employee.name)))
    }
}

/// The employee attribute a reverse lookup asks about.
fn profile_aspect(lower: &str) -> Option<Aspect> {
    // "Who knows X?" is a skill listing, not a profile question, even when X
    // happens to be an employee name.
    let who_knows = |lower: &str| {
        (lower.starts_with("who know") || lower.starts_with("qui conna"))
            && has_any(lower, SKILL_WORDS)
    };

    if has_any(lower, DEPARTMENT_WORDS)
        || lower.contains("where does")
        || lower.contains("where do")
        || lower.contains("où travaille")
        || lower.contains("ou travaille")
        || lower.contains("dove lavora")
        || lower.contains("wo arbeitet")
    {
        return Some(Aspect::Department);
    }
    if has_any(lower, POSITION_WORDS) {
        return Some(Aspect::Position);
    }
    if has_any(lower, PROJECT_WORDS) && !lower.starts_with("who works on") {
        return Some(Aspect::Projects);
    }
    if has_any(lower, SKILL_WORDS) && !who_knows(lower) {
        return Some(Aspect::Skills);
    }
    None
}

fn entity_listing(lower: &str, text: &str, found: &[EntityRef]) -> Option<Translation> {
    if has_any(lower, POSITION_WORDS) {
        if let Some(translation) = entity_branch(found, "Position", text, position_triggers()) {
            return Some(translation);
        }
    }
    if has_any(lower, PROJECT_WORDS) {
        if let Some(translation) = entity_branch(found, "Project", text, project_triggers()) {
            return Some(translation);
        }
    }
    if has_any(lower, SKILL_WORDS) {
        if let Some(translation) = entity_branch(found, "Skill", text, skill_triggers()) {
            return Some(translation);
        }
    }
    if has_any(lower, DEPARTMENT_WORDS) || has_any(lower, EMPLOYEE_WORDS) {
        if let Some(translation) = department_branch(lower, text, found) {
            return Some(translation);
        }
    }
    None
}

fn entity_branch(
    found: &[EntityRef],
    kind: &str,
    text: &str,
    triggers: &[&str],
) -> Option<Translation> {
    match single(found, kind) {
        Err(clarification) => Some(Translation::Clarify(clarification)),
        Ok(Some(entity)) => Some(Translation::Query(list_employees_for(entity))),
        // Only guess a name from the text when the graph gave us nothing;
        // otherwise "who is in Engineering?" would become a skill lookup.
        Ok(None) if found.is_empty() => target_after(text, triggers)
            .map(|name| Translation::Query(list_employees_by_value(kind, &name))),
        Ok(None) => None,
    }
}

fn department_branch(lower: &str, text: &str, found: &[EntityRef]) -> Option<Translation> {
    // "Who is in Engineering?" is answered by who-is, which already returns
    // the connected employees; do not turn it into a plain listing.
    if has_any(lower, WHO_IS_WORDS)
        && !has_any(lower, &["works", "work", "travaille", "lavora", "arbeitet"])
    {
        return None;
    }

    match single(found, "Department") {
        Err(clarification) => Some(Translation::Clarify(clarification)),
        Ok(Some(entity)) => Some(Translation::Query(list_employees_for(entity))),
        Ok(None) if found.is_empty() => target_after(text, department_triggers())
            .map(|name| Translation::Query(list_employees_by_value("Department", &name))),
        Ok(None) => None,
    }
}

fn count_target(lower: &str) -> Target {
    if has_any(lower, EMPLOYEE_NOUNS) {
        return Target::Employee;
    }
    if let Some(kind) = category_label(lower) {
        return category_target(kind);
    }
    if let Some(role) = role_target(lower) {
        return Target::Role(role);
    }
    Target::Employee
}

fn listing_target(lower: &str) -> Option<Target> {
    if let Some(kind) = category_label(lower) {
        return Some(category_target(kind));
    }
    if let Some(role) = role_target(lower) {
        return Some(Target::Role(role));
    }
    if has_any(lower, EMPLOYEE_NOUNS) {
        return Some(Target::Employee);
    }
    None
}

fn category_target(kind: &str) -> Target {
    match kind {
        "Skill" => Target::Skill,
        "Department" => Target::Department,
        "Position" => Target::Position,
        "Project" => Target::Project,
        _ => Target::Employee,
    }
}

fn role_target(lower: &str) -> Option<String> {
    ROLE_STEMS
        .iter()
        .find(|(stem, _)| lower.contains(stem))
        .map(|(_, canonical)| (*canonical).to_string())
}

fn is_reverse_reporting(lower: &str) -> bool {
    let phrases = [
        "manager of",
        "managers of",
        "supervisor of",
        "superviseur de",
        "responsable de",
        "responsabile di",
        "capo di",
        "vorgesetzte von",
        "vorgesetzter von",
        "manager de",
        "manager von",
        "reports to whom",
        "report to whom",
        "à qui",
        "a qui",
        "de qui",
        "wem ",
        "a chi",
    ];
    ((lower.contains("does ") || lower.contains("do ")) && lower.contains("report to"))
        || phrases.iter().any(|p| lower.contains(p))
        || lower.contains("'s manager")
        || lower.contains("’s manager")
}

fn single<'a>(found: &'a [EntityRef], kind: &str) -> Result<Option<&'a EntityRef>, Clarification> {
    let matches: Vec<&EntityRef> = found.iter().filter(|e| e.kind == kind).collect();
    match matches.len() {
        0 => Ok(None),
        1 => Ok(Some(matches[0])),
        _ => Err(multiple(matches.iter().map(|e| &e.name))),
    }
}

fn unique(found: &[EntityRef]) -> Result<Option<&EntityRef>, Clarification> {
    match found.len() {
        0 => Ok(None),
        1 => Ok(Some(&found[0])),
        _ => Err(multiple(found.iter().map(|e| &e.name))),
    }
}

fn multiple<'a>(names: impl Iterator<Item = &'a String>) -> Clarification {
    let mut names: Vec<String> = names.cloned().collect();
    names.sort();
    names.dedup();
    Clarification::MultipleMatches(names)
}

fn position_triggers() -> &'static [&'static str] {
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
    ]
}

fn project_triggers() -> &'static [&'static str] {
    &[
        "works on",
        "work on",
        "working on",
        "travaille sur",
        "lavora su",
        "arbeitet an",
    ]
}

fn skill_triggers() -> &'static [&'static str] {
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
    ]
}

fn department_triggers() -> &'static [&'static str] {
    &[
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
    ]
}

fn who_is_triggers() -> &'static [&'static str] {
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
        "tell me about ",
        "parle-moi de ",
        "parlami di ",
        "erzähl mir von ",
    ]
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
    if has_any(
        lower,
        &["position", "poste", "posizione", "stelle", "rolle", "rôle"],
    ) {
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
    ) || [
        "employees",
        "skills",
        "departments",
        "positions",
        "projects",
        "employés",
        "dipendenti",
        "mitarbeiter",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

// ----------------------------------------------------------------------
// Unsupported filters
// ----------------------------------------------------------------------

fn detect_unsupported(lower: &str) -> Option<Unsupported> {
    if contains_year(lower)
        || has_word(
            lower,
            &[
                "hired",
                "hire",
                "since",
                "tenure",
                "seniority",
                "last year",
                "this year",
                "start date",
                "embauché",
                "embauche",
                "assunto",
                "eingestellt",
                "dernière année",
                "letztes jahr",
                "anno scorso",
            ],
        )
    {
        return Some(Unsupported::Date);
    }
    if has_word(
        lower,
        &[
            "salary",
            "salaries",
            "earn",
            "earns",
            "paid",
            "compensation",
            "wage",
            "wages",
            "salaire",
            "gehalt",
            "stipendio",
        ],
    ) {
        return Some(Unsupported::Salary);
    }
    if has_word(
        lower,
        &[
            "remote",
            "office",
            "based",
            "location",
            "city",
            "country",
            "télétravail",
            "teletravail",
            "bureau",
            "standort",
            "sede",
            "ufficio",
        ],
    ) {
        return Some(Unsupported::Location);
    }
    if has_word(
        lower,
        &[
            "degree",
            "certification",
            "age",
            "gender",
            "full-time",
            "part-time",
            "contract",
            "diploma",
        ],
    ) {
        return Some(Unsupported::Other);
    }
    None
}

fn contains_year(lower: &str) -> bool {
    lower.split(|c: char| !c.is_ascii_digit()).any(|token| {
        token.len() == 4
            && token
                .parse::<u32>()
                .is_ok_and(|year| (1900..=2099).contains(&year))
    })
}

// ----------------------------------------------------------------------
// Text utilities
// ----------------------------------------------------------------------

fn has_any(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|word| lower.contains(*word))
}

fn has_word(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|word| contains_word(lower, word))
}

/// True when `needle` occurs in `haystack` as a whole word.
fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(pos) = haystack[from..].find(needle) {
        let start = from + pos;
        let end = start + needle.len();
        let before_ok = haystack[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

/// Lowercase and strip diacritics so "Ingenierie" resolves "Ingénierie".
fn fold_latin(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        for lower in ch.to_lowercase() {
            let mapped = match lower {
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
                'ç' | 'ć' | 'č' => 'c',
                'ď' => 'd',
                'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' => 'e',
                'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => 'i',
                'ł' => 'l',
                'ñ' | 'ń' => 'n',
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ő' => 'o',
                'ř' => 'r',
                'ś' | 'š' => 's',
                'ť' => 't',
                'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
                'ý' | 'ÿ' => 'y',
                'ź' | 'ż' => 'z',
                'ß' => {
                    out.push_str("ss");
                    continue;
                }
                'œ' => {
                    out.push_str("oe");
                    continue;
                }
                'æ' => {
                    out.push_str("ae");
                    continue;
                }
                'ø' => 'o',
                _ => lower,
            };
            out.push(mapped);
        }
    }
    out
}

/// Uppercase initials of a multi-word name ("Human Resources" → "HR").
///
/// Only forms written in capitals in the question are accepted, so "me" and
/// "of" never resolve to Matthew Evans or Owen Fitzgerald.
fn acronym(text: &str, name: &str) -> Option<String> {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if words.len() < 2 {
        return None;
    }
    let initials: String = words
        .iter()
        .filter_map(|word| word.chars().next())
        .collect::<String>()
        .to_uppercase();
    if initials.chars().count() < 2 || !text.contains(&initials) {
        return None;
    }
    Some(initials)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];

    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j] + cost)
                .min(previous[j + 1] + 1)
                .min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// Collapse whitespace, normalize curly apostrophes and strip trailing
/// sentence punctuation (including a stray space before the question mark).
fn clean(input: &str) -> String {
    input
        .replace('’', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['?', '!', ';', '.', ','])
        .trim()
        .to_string()
}

/// Return the text following the first matching trigger.
///
/// `to_lowercase()` can change a character's byte length (`ẞ` → `ß`), so an
/// offset found in the lowered string is not a valid offset in the original.
fn after<'a>(text: &'a str, needle: &str) -> Option<&'a str> {
    let mut lower = String::with_capacity(text.len());
    let mut origin: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (idx, ch) in text.char_indices() {
        for lc in ch.to_lowercase() {
            lower.push(lc);
        }
        origin.resize(lower.len(), idx);
    }
    origin.push(text.len());

    let needle = needle.to_lowercase();
    let start = lower.find(&needle)?;
    let end = start + needle.len();
    let end = *origin.get(end).unwrap_or(&text.len());
    text.get(end..)
}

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

/// Trim punctuation, surrounding quotes and leading articles.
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

// ----------------------------------------------------------------------
// Query rendering
// ----------------------------------------------------------------------

fn label_parts(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "Skill" => ("Skill", "s", "skill"),
        "Department" => ("Department", "d", "department"),
        "Position" => ("Position", "p", "position"),
        "Project" => ("Project", "pr", "project"),
        _ => ("Employee", "e", "employee"),
    }
}

/// `alias` matches the node by name, title or id.
fn entity_match(alias: &str, param: &str) -> String {
    format!(
        "toLower(coalesce({alias}.name, '')) = toLower(${param}) \
         OR toLower(coalesce({alias}.title, '')) = toLower(${param}) \
         OR toLower(coalesce({alias}.id, '')) = toLower(${param})"
    )
}

fn count_all(target: &Target) -> NaturalQuery {
    match target {
        Target::Role(role) => NaturalQuery::new(
            "MATCH (e:Employee)-[r]->(p:Position)\n\
             WHERE toLower(coalesce(p.title, '')) CONTAINS toLower($role)\n\
             RETURN count(DISTINCT e) AS employees"
                .to_string(),
        )
        .bind("role", role),
        _ => NaturalQuery::new(count_query(target.label())),
    }
}

fn list_all(target: &Target) -> NaturalQuery {
    match target {
        Target::Role(role) => NaturalQuery::new(
            "MATCH (e:Employee)-[r]->(p:Position)\n\
             WHERE toLower(coalesce(p.title, '')) CONTAINS toLower($role)\n\
             RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee"
                .to_string(),
        )
        .bind("role", role),
        _ => NaturalQuery::new(list_query(target.label())),
    }
}

impl Target {
    fn label(&self) -> &str {
        match self {
            Target::Employee => "Employee",
            Target::Skill => "Skill",
            Target::Department => "Department",
            Target::Position => "Position",
            Target::Project => "Project",
            Target::Role(_) => "Employee",
        }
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
        _ => {
            "MATCH (e:Employee) RETURN elementId(e) AS employee_id, e.name AS employee".to_string()
        }
    }
}

fn count_scoped(target: &Target, scope: &EntityRef) -> Option<NaturalQuery> {
    match scope.kind {
        "Employee" => match target {
            Target::Employee => Some(count_reports_to(&scope.name)),
            _ => {
                let (label, alias, column) = label_parts(target.label());
                Some(
                    NaturalQuery::new(format!(
                        "MATCH (e:Employee)-[r]->({alias}:{label})\n\
                         WHERE {}\n\
                         RETURN count(DISTINCT {alias}) AS {column}s",
                        entity_match("e", "name")
                    ))
                    .bind("name", &scope.name),
                )
            }
        },
        _ => match target {
            Target::Employee => Some(count_employees_for(scope)),
            _ => None,
        },
    }
}

fn count_employees_for(scope: &EntityRef) -> NaturalQuery {
    let (label, alias, _) = label_parts(scope.kind);
    NaturalQuery::new(format!(
        "MATCH (e:Employee)-[r]->({alias}:{label})\n\
         WHERE {}\n\
         RETURN count(DISTINCT e) AS employees",
        entity_match(alias, "name")
    ))
    .bind("name", &scope.name)
}

fn count_reports_to(manager: &str) -> NaturalQuery {
    NaturalQuery::new(
        "MATCH (e:Employee)-[r]->(m:Employee)\n\
         WHERE toLower(coalesce(m.name, '')) = toLower($name) \
         OR toLower(coalesce(m.id, '')) = toLower($name)\n\
         RETURN count(DISTINCT e) AS reports"
            .to_string(),
    )
    .bind("name", manager)
}

fn count_manager_of(employee: &str) -> NaturalQuery {
    NaturalQuery::new(
        "MATCH (e:Employee)-[r]->(m:Employee)\n\
         WHERE toLower(coalesce(e.name, '')) = toLower($name) \
         OR toLower(coalesce(e.id, '')) = toLower($name)\n\
         RETURN count(DISTINCT m) AS managers"
            .to_string(),
    )
    .bind("name", employee)
}

fn list_employees_for(entity: &EntityRef) -> NaturalQuery {
    list_employees_by_value(entity.kind, &entity.name)
}

fn list_employees_by_value(kind: &str, name: &str) -> NaturalQuery {
    let (label, alias, column) = label_parts(kind);
    NaturalQuery::new(format!(
        "MATCH (e:Employee)-[r]->({alias}:{label})\n\
         WHERE {}\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId({alias}) AS {column}_id, coalesce({alias}.name, {alias}.title) AS {column}",
        entity_match(alias, "name")
    ))
    .bind("name", name)
}

fn reports_to(manager: &str) -> NaturalQuery {
    NaturalQuery::new(
        "MATCH (e:Employee)-[r]->(m:Employee)\n\
         WHERE toLower(coalesce(m.name, '')) = toLower($name) \
         OR toLower(coalesce(m.id, '')) = toLower($name)\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(m) AS manager_id, m.name AS reports_to"
            .to_string(),
    )
    .bind("name", manager)
}

fn manager_of(employee: &str) -> NaturalQuery {
    NaturalQuery::new(
        "MATCH (e:Employee)-[r]->(m:Employee)\n\
         WHERE toLower(coalesce(e.name, '')) = toLower($name) \
         OR toLower(coalesce(e.id, '')) = toLower($name)\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId(m) AS manager_id, m.name AS manager"
            .to_string(),
    )
    .bind("name", employee)
}

fn profile_query(employee: &str, aspect: Aspect) -> NaturalQuery {
    let kind = match aspect {
        Aspect::Department => "Department",
        Aspect::Position => "Position",
        Aspect::Skills => "Skill",
        Aspect::Projects => "Project",
    };
    let (label, alias, column) = label_parts(kind);
    NaturalQuery::new(format!(
        "MATCH (e:Employee)-[r]->({alias}:{label})\n\
         WHERE {}\n\
         RETURN DISTINCT elementId(e) AS employee_id, e.name AS employee, \
         elementId({alias}) AS {column}_id, coalesce({alias}.name, {alias}.title) AS {column}",
        entity_match("e", "name")
    ))
    .bind("name", employee)
}

fn who_is_query(entity: &EntityRef) -> NaturalQuery {
    if entity.kind == "Employee" {
        return generic_query(&entity.name);
    }
    let (label, _, column) = label_parts(entity.kind);
    NaturalQuery::new(format!(
        "MATCH (n:{label})\n\
         WHERE {}\n\
         OPTIONAL MATCH (e:Employee)-[r]->(n)\n\
         RETURN coalesce(n.name, n.title) AS {column}, e.name AS employee, \
         elementId(n) AS {column}_id, elementId(e) AS employee_id",
        entity_match("n", "name")
    ))
    .bind("name", &entity.name)
}

fn generic_query(name: &str) -> NaturalQuery {
    NaturalQuery::new(
        "MATCH (n)\n\
         WHERE toLower(coalesce(n.name, '')) = toLower($name) \
         OR toLower(coalesce(n.title, '')) = toLower($name) \
         OR toLower(coalesce(n.id, '')) = toLower($name)\n\
         RETURN coalesce(n.name, n.title) AS name, elementId(n) AS node_id"
            .to_string(),
    )
    .bind("name", name)
}

// ----------------------------------------------------------------------
// Public text
// ----------------------------------------------------------------------

/// Words that start a Cypher statement; used to auto-detect raw queries.
pub fn looks_like_cypher(input: &str) -> bool {
    let first = input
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
             • Quelles compétences a John Smith ?\n\
             • Dans quel département travaille John Smith ?\n\
             • Qui est le manager de John Smith ?\n\
             • Montrez tous les employés de Engineering\n\
             • Qui travaille comme CTO ?\n\
             • Qui rend compte à John Smith ?\n\
             • Liste tous les employés / compétences / départements / positions / projets\n\
             Passez à l'onglet Cypher pour exécuter une requête directement."
        }
        "it" => {
            "Non sono riuscito a trasformarlo in una query. Prova domande come:\n\
             • Chi conosce Python?\n\
             • Quali competenze ha John Smith?\n\
             • In quale dipartimento lavora John Smith?\n\
             • Chi è il manager di John Smith?\n\
             • Mostra tutti i dipendenti di Engineering\n\
             • Chi lavora come CTO?\n\
             • Chi riporta a John Smith?\n\
             • Elenca tutti i dipendenti / competenze / dipartimenti / posizioni / progetti\n\
             Passa alla scheda Cypher per eseguire una query direttamente."
        }
        "de" => {
            "Ich konnte daraus keine Abfrage erstellen. Versuchen Sie zum Beispiel:\n\
             • Wer kennt Python?\n\
             • Welche Fähigkeiten hat John Smith?\n\
             • In welcher Abteilung arbeitet John Smith?\n\
             • Wer ist der Vorgesetzte von John Smith?\n\
             • Zeigen Sie mir alle Mitarbeiter in Engineering\n\
             • Wer arbeitet als CTO?\n\
             • Wer berichtet an John Smith?\n\
             • Alle Mitarbeiter / Fähigkeiten / Abteilungen / Positionen / Projekte auflisten\n\
             Wechseln Sie zum Cypher-Tab, um eine Abfrage direkt auszuführen."
        }
        _ => {
            "I couldn't turn that into a query. Try questions like:\n\
             • Who knows Python?\n\
             • What skills does John Smith have?\n\
             • Which department does John Smith work in?\n\
             • Who is John Smith's manager?\n\
             • Show me all employees in Engineering\n\
             • Who works as CTO?\n\
             • Who reports to John Smith?\n\
             • List all employees / skills / departments / positions / projects\n\
             Switch to the Cypher tab to run a query directly."
        }
    }
}

/// Localized explanation for a question that was understood but not answered.
pub fn clarification_text(clarification: &Clarification, lang: &str) -> String {
    match clarification {
        Clarification::MultipleMatches(names) => {
            let names = names.join(", ");
            match lang {
                "fr" => format!(
                    "J'ai trouvé plusieurs noms correspondants ({names}). Posez la question pour un seul à la fois."
                ),
                "it" => format!(
                    "Ho trovato più nomi corrispondenti ({names}). Fai la domanda per uno alla volta."
                ),
                "de" => format!(
                    "Ich habe mehrere passende Namen gefunden ({names}). Bitte fragen Sie nach einem davon."
                ),
                _ => format!(
                    "I found more than one matching name ({names}). Please ask about one at a time."
                ),
            }
        }
        Clarification::UnsupportedReporting => match lang {
            "fr" => "Les liens hiérarchiques ne sont enregistrés qu'entre employés. Nommez un employé.".to_string(),
            "it" => "Le relazioni gerarchiche sono registrate solo tra dipendenti. Indica un dipendente.".to_string(),
            "de" => "Berichtslinien sind nur zwischen Mitarbeitern gespeichert. Bitte nennen Sie einen Mitarbeiter.".to_string(),
            _ => "Reporting lines are only recorded between employees. Please name an employee.".to_string(),
        },
        Clarification::UnsupportedCombination => match lang {
            "fr" => "Je ne peux pas encore combiner ces filtres. Posez la question pour une seule entité à la fois.".to_string(),
            "it" => "Non posso ancora combinare questi filtri. Fai la domanda per una sola entità.".to_string(),
            "de" => "Ich kann diese Filter noch nicht kombinieren. Bitte fragen Sie nach jeweils einer Entität.".to_string(),
            _ => "I can't combine those filters yet. Please ask about one entity at a time.".to_string(),
        },
        Clarification::UnsupportedFilter(reason) => {
            let field = match (reason, lang) {
                (Unsupported::Date, "fr") => "les dates ou les années",
                (Unsupported::Date, "it") => "le date o gli anni",
                (Unsupported::Date, "de") => "Daten oder Jahre",
                (Unsupported::Date, _) => "dates or years",
                (Unsupported::Salary, "fr") => "le salaire",
                (Unsupported::Salary, "it") => "lo stipendio",
                (Unsupported::Salary, "de") => "das Gehalt",
                (Unsupported::Salary, _) => "salary",
                (Unsupported::Location, "fr") => "le bureau ou le lieu",
                (Unsupported::Location, "it") => "l'ufficio o la sede",
                (Unsupported::Location, "de") => "Büro oder Standort",
                (Unsupported::Location, _) => "office or location",
                (Unsupported::Other, "fr") => "ce critère",
                (Unsupported::Other, "it") => "questo criterio",
                (Unsupported::Other, "de") => "dieses Kriterium",
                (Unsupported::Other, _) => "that filter",
            };
            match lang {
                "fr" => format!(
                    "Je ne peux pas encore filtrer par {field}. Essayez de nommer un département, une compétence, un poste, un projet ou un manager."
                ),
                "it" => format!(
                    "Non posso ancora filtrare per {field}. Prova a indicare un dipartimento, una competenza, una posizione, un progetto o un manager."
                ),
                "de" => format!(
                    "Ich kann noch nicht nach {field} filtern. Nennen Sie eine Abteilung, eine Fähigkeit, eine Position, ein Projekt oder einen Vorgesetzten."
                ),
                _ => format!(
                    "I can't filter by {field} yet. Try naming a department, skill, position, project, or manager."
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use tear_pbt::prelude::*;

    fn empty() -> EntityIndex {
        EntityIndex::default()
    }

    fn seeded() -> EntityIndex {
        EntityIndex {
            employees: vec![
                "John Smith".into(),
                "Sarah Johnson".into(),
                "Kevin Rodriguez".into(),
            ],
            skills: vec!["Python".into(), "Go".into(), "Machine Learning".into()],
            departments: vec![
                "Engineering".into(),
                "Human Resources".into(),
                "Sales".into(),
                "Marketing".into(),
            ],
            positions: vec!["CTO".into(), "Software Engineer".into(), "CFO".into()],
            projects: vec!["Cloud Migration".into()],
        }
    }

    fn query(input: &str, index: &EntityIndex) -> NaturalQuery {
        match translate(input, index) {
            Translation::Query(query) => query,
            other => panic!("{input:?} should translate to a query, got {other:?}"),
        }
    }

    fn cypher(input: &str, index: &EntityIndex) -> String {
        query(input, index).cypher
    }

    fn param<'a>(query: &'a NaturalQuery, key: &str) -> &'a str {
        query
            .params
            .get(key)
            .map(String::as_str)
            .unwrap_or_else(|| panic!("missing parameter {key:?} in {:?}", query.params))
    }

    fn clarification(input: &str, index: &EntityIndex) -> Clarification {
        match translate(input, index) {
            Translation::Clarify(clarification) => clarification,
            other => panic!("{input:?} should clarify, got {other:?}"),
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
        let query = query("who knows Python ?", &empty());
        assert!(query.cypher.contains("MATCH (e:Employee)-[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn translates_french_skill_question() {
        let query = query("Qui connaît Python ?", &seeded());
        assert!(query.cypher.contains("[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn translates_french_competent_question() {
        let query = query("Qui est compétent en Python ?", &seeded());
        assert!(query.cypher.contains("AS employee"));
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn translates_french_department_question() {
        let query = query("Montrez tous les employés de l'Engineering", &seeded());
        assert!(query.cypher.contains("[r]->(d:Department)"));
        assert_eq!(param(&query, "name"), "Engineering");
    }

    #[test]
    fn translates_italian_skill_question() {
        let query = query("Chi è esperto in Python?", &seeded());
        assert!(query.cypher.contains("[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn translates_italian_department_question() {
        let query = query("Mostra tutti i dipendenti di Engineering", &seeded());
        assert!(query.cypher.contains("[r]->(d:Department)"));
        assert_eq!(param(&query, "name"), "Engineering");
    }

    #[test]
    fn translates_german_skill_question() {
        let query = query("Wer ist in Python erfahren?", &seeded());
        assert!(query.cypher.contains("[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn translates_german_department_question() {
        let query = query("Zeigen Sie mir alle Mitarbeiter in Engineering", &seeded());
        assert!(query.cypher.contains("[r]->(d:Department)"));
        assert_eq!(param(&query, "name"), "Engineering");
    }

    #[test]
    fn translates_german_position_question() {
        let query = query("Wer arbeitet als CTO?", &seeded());
        assert!(query.cypher.contains("[r]->(p:Position)"));
        assert_eq!(param(&query, "name"), "CTO");
    }

    #[test]
    fn translates_english_department_question() {
        let query = query("Show me all employees in Engineering", &empty());
        assert!(query.cypher.contains("[r]->(d:Department)"));
        assert_eq!(param(&query, "name"), "Engineering");
    }

    #[test]
    fn translates_reporting_question() {
        let query = query("Qui rend compte à John Smith ?", &seeded());
        assert!(query.cypher.contains("AS reports_to"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn who_is_query_includes_connected_people() {
        let query = query("Who is the CTO?", &seeded());
        assert!(query.cypher.contains("OPTIONAL MATCH"));
        assert!(query.cypher.contains("AS employee,"), "{}", query.cypher);
        assert!(query.cypher.contains("elementId(n) AS position_id"));
        assert!(query.cypher.contains("elementId(e) AS employee_id"));
        assert_eq!(param(&query, "name"), "CTO");
    }

    #[test]
    fn escapes_values_through_parameters() {
        let query = query("who knows O'Brien", &empty());
        assert!(query.cypher.contains("toLower($name)"));
        assert!(!query.cypher.contains("O'Brien"));
        assert_eq!(param(&query, "name"), "O'Brien");
    }

    #[test]
    fn unknown_returns_help() {
        assert_eq!(
            translate("what is the meaning of life", &empty()),
            Translation::Help
        );
    }

    #[test]
    fn help_and_clarifications_are_localized() {
        assert!(help_text("fr").contains("Essayez"));
        assert!(help_text("it").contains("Prova"));
        assert!(help_text("de").contains("Versuchen"));
        assert!(help_text("en").contains("Try"));

        let multiple = Clarification::MultipleMatches(vec!["Go".into(), "Python".into()]);
        assert!(clarification_text(&multiple, "fr").contains("plusieurs noms"));
        assert!(clarification_text(&multiple, "de").contains("mehrere passende Namen"));

        let reporting = Clarification::UnsupportedReporting;
        assert!(clarification_text(&reporting, "en").contains("between employees"));
        assert!(clarification_text(&reporting, "de").contains("zwischen Mitarbeitern"));

        let date = Clarification::UnsupportedFilter(Unsupported::Date);
        assert!(clarification_text(&date, "en").contains("dates or years"));
        assert!(clarification_text(&date, "it").contains("date o gli anni"));
    }

    #[test]
    fn count_question_with_department_returns_a_count() {
        let query = query("How many employees are in Engineering?", &seeded());
        assert!(
            query.cypher.contains("count(DISTINCT e)"),
            "{}",
            query.cypher
        );
        assert!(query.cypher.contains("d:Department"));
        assert_eq!(param(&query, "name"), "Engineering");
    }

    #[test]
    fn count_question_with_project_returns_a_count() {
        let query = query(
            "How many people work on the Cloud Migration project?",
            &seeded(),
        );
        assert!(
            query.cypher.contains("count(DISTINCT e)"),
            "{}",
            query.cypher
        );
        assert_eq!(param(&query, "name"), "Cloud Migration");
    }

    #[test]
    fn count_question_with_skill_returns_a_count() {
        let query = query("How many employees know Python?", &seeded());
        assert!(
            query.cypher.contains("count(DISTINCT e)"),
            "{}",
            query.cypher
        );
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn count_question_about_an_employees_skills() {
        let query = query("How many skills does John Smith have?", &seeded());
        assert!(query.cypher.contains("count(DISTINCT s) AS skills"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn bare_count_question_counts_the_label() {
        assert_eq!(
            cypher("How many employees?", &seeded()),
            "MATCH (e:Employee) RETURN count(e) AS employees"
        );
        assert!(cypher("How many skills?", &seeded()).contains("count(s)"));
    }

    #[test]
    fn count_question_with_trailing_space_and_punctuation() {
        let query = query("How many employees in total ?.", &seeded());
        assert_eq!(
            query.cypher,
            "MATCH (e:Employee) RETURN count(e) AS employees"
        );
        assert!(query.params.is_empty());
    }

    #[test]
    fn count_question_scopes_to_the_manager() {
        let query = query("How many people report to John Smith?", &seeded());
        assert!(query.cypher.contains("count(DISTINCT e) AS reports"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn count_question_asks_for_managers_in_reverse() {
        let query = query("How many people does John Smith report to?", &seeded());
        assert!(query.cypher.contains("count(DISTINCT m) AS managers"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn reverse_lookup_finds_the_department() {
        let query = query("Which department does John Smith work in?", &seeded());
        assert!(query.cypher.contains("[r]->(d:Department)"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn reverse_lookup_finds_the_position() {
        let query = query("What position does Sarah Johnson hold?", &seeded());
        assert!(query.cypher.contains("[r]->(p:Position)"));
        assert_eq!(param(&query, "name"), "Sarah Johnson");
    }

    #[test]
    fn reverse_lookup_finds_the_skills() {
        let query = query("What skills does John Smith have?", &seeded());
        assert!(query.cypher.contains("[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn reverse_lookup_finds_the_projects() {
        let query = query("What projects is Kevin Rodriguez on?", &seeded());
        assert!(query.cypher.contains("[r]->(pr:Project)"));
        assert_eq!(param(&query, "name"), "Kevin Rodriguez");
    }

    #[test]
    fn possessive_skills_is_a_profile_not_a_listing() {
        let query = query("Show me Sarah Johnson's skills", &seeded());
        assert!(query.cypher.contains("WHERE"));
        assert!(query.cypher.contains("[r]->(s:Skill)"));
        assert_eq!(param(&query, "name"), "Sarah Johnson");
        assert!(!query.cypher.contains("MATCH (s:Skill) RETURN"));
    }

    #[test]
    fn reporting_direction_is_respected() {
        let forward = query("Who reports to John Smith?", &seeded());
        assert!(forward.cypher.contains("AS reports_to"));

        let reverse = query("Who does John Smith report to?", &seeded());
        assert!(reverse.cypher.contains("AS manager"));
        assert!(!reverse.cypher.contains("AS reports_to"));

        let possessive = query("Who is John Smith's manager?", &seeded());
        assert!(possessive.cypher.contains("AS manager"));
        assert!(!possessive.cypher.contains("AS reports_to"));
    }

    #[test]
    fn manages_direction_is_respected() {
        let manages = query("Who does John Smith manage?", &seeded());
        assert!(manages.cypher.contains("AS reports_to"));

        let managed_by = query("Who manages John Smith?", &seeded());
        assert!(managed_by.cypher.contains("AS manager"));
        assert!(!managed_by.cypher.contains("AS reports_to"));
    }

    #[test]
    fn unsupported_filters_are_not_silently_dropped() {
        assert_eq!(
            clarification("How many employees were hired in 2024?", &seeded()),
            Clarification::UnsupportedFilter(Unsupported::Date)
        );
        assert_eq!(
            clarification("How many employees earn more than 50000?", &seeded()),
            Clarification::UnsupportedFilter(Unsupported::Salary)
        );
        assert_eq!(
            clarification("Who is based in London?", &seeded()),
            Clarification::UnsupportedFilter(Unsupported::Location)
        );
        assert_eq!(
            clarification("How many employees have a degree?", &seeded()),
            Clarification::UnsupportedFilter(Unsupported::Other)
        );
    }

    #[test]
    fn multiple_entities_are_never_silently_ignored() {
        assert_eq!(
            clarification("Who knows Python and Go?", &seeded()),
            Clarification::MultipleMatches(vec!["Go".into(), "Python".into()])
        );
        assert_eq!(
            clarification("Who works in Sales and Marketing?", &seeded()),
            Clarification::MultipleMatches(vec!["Marketing".into(), "Sales".into()])
        );
        assert_eq!(
            clarification("How many employees in Engineering and Sales?", &seeded()),
            Clarification::MultipleMatches(vec!["Engineering".into(), "Sales".into()])
        );
    }

    #[test]
    fn unsupported_filter_combinations_are_rejected() {
        assert_eq!(
            clarification("List all skills in Engineering", &seeded()),
            Clarification::UnsupportedCombination
        );
    }

    #[test]
    fn roles_resolve_to_position_titles() {
        let count = query("How many engineers are there?", &seeded());
        assert!(count.cypher.contains("CONTAINS toLower($role)"));
        assert_eq!(param(&count, "role"), "engineer");

        let list = query("List all engineers", &seeded());
        assert!(list.cypher.contains("CONTAINS toLower($role)"));
        assert_eq!(param(&list, "role"), "engineer");
    }

    #[test]
    fn lowercase_words_do_not_match_acronyms() {
        let mut index = seeded();
        index.employees.push("Matthew Evans".into());
        index.employees.push("Owen Fitzgerald".into());

        // "me" used to resolve to Matthew Evans and "of" to Owen Fitzgerald,
        // hijacking the question and hiding the real answer.
        let employees = query("Show me all employees", &index);
        assert!(
            employees.cypher.starts_with("MATCH (e:Employee) RETURN"),
            "{}",
            employees.cypher
        );

        let skills = query("Show me all skills", &index);
        assert_eq!(
            skills.cypher,
            "MATCH (s:Skill) RETURN elementId(s) AS skill_id, s.name AS skill"
        );

        let cfo = query("Tell me about the CFO", &index);
        assert_eq!(param(&cfo, "name"), "CFO");

        assert_eq!(
            clarification("Who is the manager of Engineering?", &index),
            Clarification::UnsupportedReporting
        );
    }

    #[test]
    fn short_entity_names_need_word_boundaries() {
        let mut index = EntityIndex::default();
        index.skills.push("Go".into());

        // "going" must not resolve to the Go skill.
        let lookup = query("Who is our CEO going forward?", &index);
        assert_ne!(lookup.params.get("name").map(String::as_str), Some("Go"));

        let lookup = query("who knows Go", &index);
        assert_eq!(param(&lookup, "name"), "Go");
    }

    #[test]
    fn trigger_offsets_survive_lowercase_length_changes() {
        // 'ẞ' is 3 bytes and lowercases to 'ß' (2 bytes): an offset taken from
        // the lowered string must not be used to slice the original.
        let query = query("ẞ who knows Python", &empty());
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn entity_matching_ignores_accents() {
        let index = EntityIndex {
            departments: vec!["Ingénierie".into()],
            ..EntityIndex::default()
        };
        let query = query("Qui travaille dans Ingenierie ?", &index);
        assert_eq!(param(&query, "name"), "Ingénierie");
    }

    #[test]
    fn entity_matching_accepts_initials() {
        let query = query("How many employees in HR?", &seeded());
        assert_eq!(param(&query, "name"), "Human Resources");
        assert!(query.cypher.contains("count(DISTINCT e)"));
    }

    #[test]
    fn entity_matching_recovers_from_a_typo() {
        let query = query("who knows Pythom", &seeded());
        assert_eq!(param(&query, "name"), "Python");
    }

    #[test]
    fn tell_me_about_returns_the_node() {
        let query = query("Tell me about John Smith", &seeded());
        assert!(query.cypher.contains("AS node_id"));
        assert_eq!(param(&query, "name"), "John Smith");
    }

    #[test]
    fn golden_corpus() {
        // question, expected fragment, expected (param, value)
        type Case = (
            &'static str,
            &'static str,
            Option<(&'static str, &'static str)>,
        );
        let cases: &[Case] = &[
            (
                "How many employees in total ?.",
                "count(e) AS employees",
                None,
            ),
            ("How many employees?", "count(e) AS employees", None),
            ("How many skills are there?", "count(s) AS skills", None),
            ("How many departments?", "count(d) AS departments", None),
            (
                "How many employees in Engineering?",
                "d:Department",
                Some(("name", "Engineering")),
            ),
            (
                "How many people work on Cloud Migration?",
                "pr:Project",
                Some(("name", "Cloud Migration")),
            ),
            ("Who knows Python?", "s:Skill", Some(("name", "Python"))),
            (
                "Who works in Engineering?",
                "d:Department",
                Some(("name", "Engineering")),
            ),
            ("Who works as CTO?", "p:Position", Some(("name", "CTO"))),
            (
                "Who works on Cloud Migration?",
                "pr:Project",
                Some(("name", "Cloud Migration")),
            ),
            (
                "Who reports to John Smith?",
                "AS reports_to",
                Some(("name", "John Smith")),
            ),
            (
                "Who is John Smith's manager?",
                "AS manager",
                Some(("name", "John Smith")),
            ),
            (
                "What skills does John Smith have?",
                "s:Skill",
                Some(("name", "John Smith")),
            ),
            (
                "Which department does Sarah Johnson work in?",
                "d:Department",
                Some(("name", "Sarah Johnson")),
            ),
            (
                "What projects is Kevin Rodriguez on?",
                "pr:Project",
                Some(("name", "Kevin Rodriguez")),
            ),
            ("List all employees", "elementId(e) AS employee_id", None),
            ("Show all skills", "MATCH (s:Skill)", None),
            (
                "Combien d'employés au total ?",
                "count(e) AS employees",
                None,
            ),
            ("Qui connaît Python ?", "s:Skill", Some(("name", "Python"))),
            (
                "Quelles compétences a John Smith ?",
                "s:Skill",
                Some(("name", "John Smith")),
            ),
            (
                "Wer arbeitet in Engineering?",
                "d:Department",
                Some(("name", "Engineering")),
            ),
            (
                "Welche Fähigkeiten hat John Smith?",
                "s:Skill",
                Some(("name", "John Smith")),
            ),
            (
                "Chi lavora in Sales?",
                "d:Department",
                Some(("name", "Sales")),
            ),
            (
                "Quali competenze ha John Smith?",
                "s:Skill",
                Some(("name", "John Smith")),
            ),
        ];

        let index = seeded();
        for (question, fragment, expected_param) in cases {
            let query = query(question, &index);
            assert!(
                query.cypher.contains(fragment),
                "{question:?}: expected {fragment:?} in {}",
                query.cypher
            );
            if let Some((key, value)) = expected_param {
                assert_eq!(param(&query, key), *value, "{question:?}");
            }
        }
    }

    // ------------------------------------------------------------------
    // Tear property tests
    // ------------------------------------------------------------------

    /// Every `$identifier` referenced by a generated query.
    fn dollar_params(cypher: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut ident = String::new();
        let mut after_dollar = false;
        for ch in cypher.chars() {
            if after_dollar {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    ident.push(ch);
                    continue;
                }
                after_dollar = false;
                if !ident.is_empty() {
                    found.insert(std::mem::take(&mut ident));
                }
            }
            if ch == '$' {
                ident.clear();
                after_dollar = true;
            }
        }
        if !ident.is_empty() {
            found.insert(ident);
        }
        found
    }

    /// The translator's contract for any input: it either answers, clarifies
    /// or asks for help, and an answer only ever binds the values it declares
    /// as parameters (never pastes them into the query text).
    #[tear_pbt::test(runs = 200)]
    fn tear_translate_never_panics_and_parameters_are_complete() {
        let index = seeded();
        property(gen::string().max_len(40), |cx, text| {
            match translate(&text, &index) {
                Translation::Query(query) => {
                    cx.collect("query");
                    let referenced = dollar_params(&query.cypher);
                    let bound: BTreeSet<String> = query.params.keys().cloned().collect();
                    prop_assert_eq!(referenced, bound, "parameters of {:?}", text);
                    for value in query.params.values() {
                        prop_assert!(
                            !query.cypher.contains(value.as_str()),
                            "value {value:?} interpolated into {}",
                            query.cypher
                        );
                    }
                }
                Translation::Clarify(_) => cx.collect("clarify"),
                Translation::Help => cx.collect("help"),
            }
        })
        .example("".to_string())
        .example("İstanbul İ ẞ ß œ Who is ẞ".to_string())
        .example("Wer ist in Python erfahren?".to_string())
        .example("Qui est compétent en Python ?".to_string())
        .check();
    }

    /// A question naming an employee always resolves the canonical stored
    /// name, whatever case or padding the question uses.
    #[tear_pbt::test(runs = 150)]
    fn tear_entity_questions_bind_the_canonical_name() {
        let template = gen::constant_from([
            "Who is the manager of {name}?",
            "What skills does {name} have?",
            "Which department does {name} work in?",
            "Who reports to {name}?",
            "Tell me about {name}",
            "How many people report to {name}?",
        ]);
        let name = gen::alphanumeric()
            .min_len(3)
            .max_len(6)
            .map(|suffix| format!("Zq{suffix}"));

        property(gen::tuple((name, template)), |cx, (name, template)| {
            let mut index = seeded();
            index.employees.push(name.clone());
            let question = template.replace("{name}", &name);
            match translate(&question, &index) {
                Translation::Query(query) => {
                    cx.collect(template);
                    prop_assert!(
                        query.params.values().any(|value| value == &name),
                        "{question:?} did not bind {name:?}: {:?}",
                        query.params
                    );
                }
                other => prop_assert!(
                    false,
                    "{question:?} should answer, got {other:?}"
                ),
            }
        })
        .check();
    }

    /// Accent folding is a normal form: folding twice changes nothing.
    #[tear_pbt::test]
    fn tear_fold_latin_is_idempotent() {
        property(gen::string().max_len(24), |_cx, text| {
            let once = fold_latin(&text);
            prop_assert_eq!(fold_latin(&once), once, "folding {:?}", text);
        })
        .check();
    }

    /// Levenshtein is a metric: zero only on equal strings, and symmetric.
    #[tear_pbt::test]
    fn tear_levenshtein_is_symmetric() {
        property(
            gen::tuple((
                gen::string().max_len(12),
                gen::string().max_len(12),
            )),
            |_cx, (a, b)| {
                prop_assert_eq!(levenshtein(&a, &b), levenshtein(&b, &a), "{a:?} {b:?}");
                prop_assert_eq!(levenshtein(&a, &a), 0, "{a:?}");
            },
        )
        .check();
    }
}
