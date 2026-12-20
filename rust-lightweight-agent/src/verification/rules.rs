//! Bounded dataflow. Arguments reference earlier nodes, observed documents or
//! the response. No filesystem, provider, code execution or mutable policy.
use super::temporal::date;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Program {
    version: u8,
    #[serde(default)]
    operations: Vec<Node>,
    assertions: Vec<Node>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    op: String,
    args: Vec<V>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    when: Option<String>,
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Results {
    pub passed: usize,
    pub failed: usize,
    pub unknown: usize,
    pub skipped: usize,
    pub first: Option<usize>,
    pub accepted: BTreeSet<usize>,
}
impl Results {
    pub fn error(&self) -> Option<&'static str> {
        if self.unknown > 0 {
            Some("RULE_UNKNOWN")
        } else if self.failed > 0 {
            Some("BUSINESS_RULE_FAILED")
        } else {
            None
        }
    }
}

fn arity(op: &str) -> Option<std::ops::RangeInclusive<usize>> {
    Some(match op {
        "count" | "unique" | "not_null" | "not" | "abs" | "negate" | "year" | "month"
        | "quarter" | "day" | "lower" | "upper" | "trim" | "is_number" | "is_date"
        | "is_string" | "is_bool" | "is_array" | "is_object" | "distinct" | "first" | "last"
        | "all" | "any" | "nonempty" => 1..=1,
        "sum" | "average" | "min" | "max" | "median" | "group_count" => 1..=2,
        "between" | "if_else" | "filter_eq" | "filter_ne" | "filter_gt" | "filter_lt"
        | "reconcile" | "group_sum" | "currency_convert" => 3..=3,
        "eq" | "ne" | "gt" | "gte" | "lt" | "lte" | "add" | "subtract" | "multiply" | "divide"
        | "percentage" | "variance_pct" | "round" | "and" | "or" | "implies" | "before"
        | "after" | "duration_days" | "contains" | "starts_with" | "ends_with" | "subset"
        | "difference" | "union" | "intersection" | "get" | "column" | "concat" | "has_field"
        | "required_fields" | "effective_at" => 2..=2,
        _ => return None,
    })
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
impl Program {
    pub fn assertion_count(&self) -> usize {
        self.assertions.len()
    }
    pub fn sources(&self) -> impl Iterator<Item = &str> {
        self.operations
            .iter()
            .chain(&self.assertions)
            .flat_map(|n| &n.args)
            .filter_map(|v| v.as_str()?.strip_prefix("@source."))
    }
    pub fn validate(&self, task: Option<&str>) -> Result<(), String> {
        let bad = || "invalid verification plan".to_owned();
        if self.version != 1
            || self.operations.len() > 48
            || self.assertions.is_empty()
            || self.assertions.len() > 32
        {
            return Err(bad());
        }
        let mut seen = BTreeMap::<&str, u8>::new();
        for (index, node) in self.operations.iter().chain(&self.assertions).enumerate() {
            let assertion = index >= self.operations.len();
            if assertion
                && !matches!(
                    node.op.as_str(),
                    "eq" | "ne"
                        | "gt"
                        | "gte"
                        | "lt"
                        | "lte"
                        | "between"
                        | "reconcile"
                        | "and"
                        | "or"
                        | "implies"
                        | "not"
                        | "before"
                        | "after"
                        | "contains"
                        | "starts_with"
                        | "ends_with"
                        | "is_date"
                        | "is_number"
                        | "is_string"
                        | "is_bool"
                        | "is_array"
                        | "is_object"
                        | "not_null"
                        | "nonempty"
                        | "has_field"
                        | "required_fields"
                        | "all"
                        | "any"
                        | "unique"
                        | "subset"
                )
            {
                return Err(bad());
            }
            if !key(&node.id)
                || seen.contains_key(node.id.as_str())
                || !arity(&node.op).is_some_and(|r| r.contains(&node.args.len()))
            {
                return Err(bad());
            }
            if let Some(when) = &node.when
                && (!assertion || !seen.contains_key(when.as_str()) || task.is_some())
            {
                return Err(bad());
            }
            let mut deps = 0;
            for arg in &node.args {
                if arg.is_object()
                    || arg.as_array().is_some_and(|list| {
                        list.len() > 64 || task.is_some() || list.iter().any(|v| !v.is_string())
                    })
                    || arg.is_null()
                    || arg.as_str().is_some_and(|s| s.len() > 256)
                {
                    return Err(bad());
                }
                let s = arg.as_str().unwrap_or("");
                if let Some(id) = s.strip_prefix('$') {
                    deps |= *seen.get(id).ok_or_else(bad)?
                } else if let Some(path) = s.strip_prefix("@source.") {
                    if crate::achl::validate_relative_path(path).is_err()
                        || task.is_some_and(|t| !super::evidence::input_files(t).contains(path))
                    {
                        return Err(bad());
                    }
                    deps |= 1
                } else if s == "@documents" {
                    deps |= 1
                } else if s == "@answer"
                    || s.strip_prefix("@answer.")
                        .is_some_and(|f| f.split('.').all(key))
                {
                    deps |= 2
                } else if s.starts_with('@') {
                    return Err(bad());
                } else if let Some(task) = task
                    && (arg.is_number() || s.parse::<Decimal>().is_ok())
                    && !task
                        .split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-'))
                        .any(|v| {
                            v.trim_end_matches('.')
                                == arg
                                    .as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| arg.to_string())
                        })
                {
                    return Err(bad());
                }
            }
            if assertion && (deps == 0 || (task.is_some() && deps != 3)) {
                return Err(bad());
            }
            seen.insert(&node.id, deps);
        }
        Ok(())
    }
    pub fn run(&self, docs: &BTreeMap<String, V>, answer: &V, out: &mut Results) {
        let mut vars = BTreeMap::<&str, V>::new();
        let mut remaining = 2_000_000usize;
        for (i, node) in self.operations.iter().chain(&self.assertions).enumerate() {
            let assertion = i >= self.operations.len();
            let active = node
                .when
                .as_ref()
                .map_or(Some(true), |id| vars.get(id.as_str())?.as_bool());
            let resolve = |v: &V| -> Option<V> {
                let Some(s) = v.as_str() else {
                    return Some(v.clone());
                };
                if let Some(id) = s.strip_prefix('$') {
                    return vars.get(id).cloned();
                }
                if s == "@documents" {
                    return Some(json!(docs.len()));
                }
                if let Some(path) = s.strip_prefix("@source.") {
                    return docs.get(path).cloned();
                }
                if s == "@answer" {
                    return Some(answer.clone());
                }
                if let Some(key) = s.strip_prefix("@answer.") {
                    return key
                        .split('.')
                        .try_fold(answer, |obj, k| obj.get(k))
                        .cloned();
                }
                Some(v.clone())
            };
            let value = if active == Some(true) && remaining > 0 {
                node.args
                    .iter()
                    .map(resolve)
                    .collect::<Option<Vec<_>>>()
                    .and_then(|args| evaluate(&node.op, &args))
                    .filter(|v| {
                        let size = v.to_string().len();
                        remaining = remaining.saturating_sub(size);
                        remaining > 0 && size <= 256000
                    })
            } else {
                None
            };
            if assertion {
                let id = out.passed + out.failed + out.unknown + out.skipped;
                match (active, value.as_ref().and_then(V::as_bool)) {
                    (Some(false), _) => out.skipped += 1,
                    (_, Some(true)) => {
                        out.passed += 1;
                        out.accepted.insert(id);
                    }
                    (_, Some(false)) => {
                        out.failed += 1;
                        out.first.get_or_insert(id);
                    }
                    _ => {
                        out.unknown += 1;
                        out.first.get_or_insert(id);
                    }
                }
            }
            if let Some(v) = value {
                vars.insert(&node.id, v);
            }
        }
    }
}

fn decimal(v: &V) -> Option<Decimal> {
    if v.is_number() {
        Decimal::from_str_exact(&v.to_string()).ok()
    } else {
        Decimal::from_str_exact(v.as_str()?.trim()).ok()
    }
}
fn amount(v: Decimal) -> V {
    V::String(v.normalize().to_string())
}
fn equals(a: &V, b: &V) -> Option<bool> {
    if a.is_number() || b.is_number() {
        return Some(decimal(a)? == decimal(b)?);
    }
    if a.is_null() || b.is_null() {
        return None;
    }
    Some(a == b)
}
fn evaluate(op: &str, args: &[V]) -> Option<V> {
    let a = &args[0];
    let b = args.get(1).unwrap_or(&V::Null);
    let c = args.get(2).unwrap_or(&V::Null);
    let x = || decimal(a);
    let y = || decimal(b);
    let z = || decimal(c);
    let day = || date(a.as_str()?);
    let rows = || a.as_array().filter(|r| r.len() <= 4096);
    let strings = || Some((a.as_str()?, b.as_str()?));
    let nums = || -> Option<Vec<Decimal>> {
        rows()?
            .iter()
            .map(|v| {
                decimal(if args.len() == 2 {
                    v.get(b.as_str()?)?
                } else {
                    v
                })
            })
            .collect()
    };
    let sum = |ns: &[Decimal]| ns.iter().try_fold(Decimal::ZERO, |v, n| v.checked_add(*n));
    Some(match op {
        "eq" | "ne" => json!(equals(a, b)? == (op == "eq")),
        "gt" => json!(x()? > y()?),
        "gte" => json!(x()? >= y()?),
        "lt" => json!(x()? < y()?),
        "lte" => json!(x()? <= y()?),
        "between" => {
            let (v, min, max) = (x()?, y()?, z()?);
            if min > max {
                return None;
            }
            json!(v >= min && v <= max)
        }
        "add" => amount(x()?.checked_add(y()?)?),
        "subtract" => amount(x()?.checked_sub(y()?)?),
        "multiply" => amount(x()?.checked_mul(y()?)?),
        "divide" => amount(x()?.checked_div(y()?)?),
        "percentage" => amount(x()?.checked_div(y()?)?.checked_mul(Decimal::from(100))?),
        "variance_pct" => amount(
            x()?.checked_sub(y()?)?
                .checked_div(y()?.abs())?
                .checked_mul(Decimal::from(100))?,
        ),
        "round" => amount(x()?.round_dp(u32::try_from(b.as_u64().filter(|n| *n <= 28)?).ok()?)),
        "reconcile" => json!(x()?.checked_sub(y()?)?.abs() <= z()?),
        "currency_convert" if y()? > Decimal::ZERO => amount(
            x()?.checked_mul(y()?)?
                .round_dp(u32::try_from(c.as_u64().filter(|n| *n <= 28)?).ok()?),
        ),
        "abs" => amount(x()?.abs()),
        "negate" => amount(-x()?),
        "and" | "or" | "implies" => {
            let (left, right) = (a.as_bool()?, b.as_bool()?);
            json!(match op {
                "and" => left && right,
                "or" => left || right,
                _ => !left || right,
            })
        }
        "not" => json!(!a.as_bool()?),
        "if_else" => {
            if a.as_bool()? {
                b.clone()
            } else {
                c.clone()
            }
        }
        "before" => json!(day()? < date(b.as_str()?)?),
        "after" => json!(day()? > date(b.as_str()?)?),
        "duration_days" => json!((date(b.as_str()?)? - day()?).whole_days()),
        "year" => json!(day()?.year()),
        "month" => json!(day()?.month() as u8),
        "quarter" => json!((day()?.month() as u8 - 1) / 3 + 1),
        "day" => json!(day()?.day()),
        "is_date" => json!(day().is_some()),
        "is_number" => json!(x().is_some()),
        "is_string" => json!(a.is_string()),
        "is_bool" => json!(a.is_boolean()),
        "is_array" => json!(a.is_array()),
        "is_object" => json!(a.is_object()),
        "not_null" => json!(!a.is_null()),
        "nonempty" => json!(match a {
            V::Array(v) => !v.is_empty(),
            V::Object(v) => !v.is_empty(),
            V::String(v) => !v.trim().is_empty(),
            _ => return None,
        }),
        "lower" => json!(a.as_str()?.to_lowercase()),
        "upper" => json!(a.as_str()?.to_uppercase()),
        "trim" => json!(a.as_str()?.trim()),
        "contains" => json!(if let Some(s) = a.as_str() {
            s.contains(b.as_str()?)
        } else {
            rows()?.contains(b)
        }),
        "starts_with" => json!(strings()?.0.starts_with(strings()?.1)),
        "ends_with" => json!(strings()?.0.ends_with(strings()?.1)),
        "count" => json!(rows()?.len()),
        "get" => {
            if let Some(key) = b.as_str() {
                a.get(key)?.clone()
            } else {
                a.get(usize::try_from(b.as_u64()?).ok()?)?.clone()
            }
        }
        "has_field" => json!(a.as_object()?.contains_key(b.as_str()?)),
        "required_fields" => json!(b.as_array()?.iter().all(|f| {
            f.as_str()
                .is_some_and(|k| a.get(k).is_some_and(|v| !v.is_null()))
        })),
        "first" => rows()?.first()?.clone(),
        "last" => rows()?.last()?.clone(),
        "all" | "any" => {
            let vs = rows()?.iter().map(V::as_bool).collect::<Option<Vec<_>>>()?;
            if vs.is_empty() {
                return None;
            }
            json!(if op == "all" {
                vs.iter().all(|v| *v)
            } else {
                vs.contains(&true)
            })
        }
        "column" => V::Array(
            rows()?
                .iter()
                .map(|v| v.get(b.as_str()?).cloned())
                .collect::<Option<_>>()?,
        ),
        "concat" => {
            let mut list = rows()?.clone();
            list.extend_from_slice(b.as_array()?);
            V::Array(list)
        }
        "filter_eq" | "filter_ne" | "filter_gt" | "filter_lt" => {
            let mut list = vec![];
            for row in rows()? {
                let field = row.get(b.as_str()?)?;
                let keep = match op {
                    "filter_eq" => equals(field, c)?,
                    "filter_ne" => !equals(field, c)?,
                    "filter_gt" => decimal(field)? > z()?,
                    _ => decimal(field)? < z()?,
                };
                if keep {
                    list.push(row.clone())
                }
            }
            V::Array(list)
        }
        "sum" | "min" | "max" | "average" | "median" => {
            let mut ns = nums()?;
            if ns.is_empty() {
                return None;
            }
            amount(match op {
                "sum" => sum(&ns)?,
                "average" => sum(&ns)?.checked_div(Decimal::from(ns.len()))?,
                "min" => *ns.iter().min()?,
                "max" => *ns.iter().max()?,
                _ => {
                    ns.sort();
                    let mid = ns.len() / 2;
                    ns[mid]
                        .checked_add(ns[(ns.len() - 1) / 2])?
                        .checked_div(Decimal::TWO)?
                }
            })
        }
        "group_count" | "group_sum" => {
            let mut groups = BTreeMap::<String, Decimal>::new();
            for row in rows()? {
                let k = if args.len() == 1 {
                    row
                } else {
                    row.get(b.as_str()?)?
                };
                let total = groups.entry(k.as_str()?.to_string()).or_default();
                *total = total.checked_add(if op == "group_sum" {
                    decimal(row.get(c.as_str()?)?)?
                } else {
                    Decimal::ONE
                })?;
            }
            V::Object(groups.into_iter().map(|(k, v)| (k, amount(v))).collect())
        }
        "distinct" | "unique" | "subset" | "difference" | "union" | "intersection" => {
            let mut left = rows()?.iter().map(V::to_string).collect::<BTreeSet<_>>();
            if op == "unique" {
                return Some(json!(left.len() == rows()?.len()));
            }
            if op != "distinct" {
                let right = b
                    .as_array()?
                    .iter()
                    .map(V::to_string)
                    .collect::<BTreeSet<_>>();
                match op {
                    "subset" => return Some(json!(left.is_subset(&right))),
                    "union" => left.extend(right),
                    "difference" => left.retain(|v| !right.contains(v)),
                    _ => left.retain(|v| right.contains(v)),
                }
            }
            V::Array(
                left.iter()
                    .map(|s| serde_json::from_str(s).ok())
                    .collect::<Option<_>>()?,
            )
        }
        "effective_at" => effective(rows()?, b.as_str()?)?,
        _ => return None,
    })
}

// Resolve only an explicit, unbranched amendment chain for one subject/field.
fn effective(rows: &[V], as_of: &str) -> Option<V> {
    let cutoff = date(as_of)?;
    let mut versions = vec![];
    let mut ids = BTreeSet::new();
    for row in rows {
        let d = date(row.get("effectiveDate")?.as_str()?)?;
        if d <= cutoff {
            versions.push((d, row));
        }
    }
    versions.sort_by_key(|(d, _)| *d);
    let mut previous = None;
    let mut latest = None;
    for (d, row) in versions {
        let id = row.get("id")?.as_str()?;
        let parent = match row.get("supersedes") {
            None | Some(V::Null) => None,
            Some(v) => Some(v.as_str()?),
        };
        if id.is_empty() || !ids.insert(id) || parent != previous {
            return None;
        }
        let scope = (
            row.get("entity")?.as_str()?,
            row.get("field")?.as_str()?,
            row.get("scope"),
            row.get("unit"),
        );
        if latest.is_some_and(|(old, prior, _)| d <= old || scope != prior) {
            return None;
        }
        latest = Some((d, scope, row));
        previous = Some(id);
    }
    Some(latest?.2.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verification::evidence::document;
    #[test]
    fn rejects_unsupported_operators_forward_dependencies_and_ungrounded_literals() {
        let valid = json!({"version":1,"operations":[{"id":"n","op":"count","args":["@source.a.csv"]}],"assertions":[{"id":"enough","op":"eq","args":["@answer.rows","$n"]}]});
        let validate = |raw: V| {
            serde_json::from_value::<Program>(raw)
                .unwrap()
                .validate(Some("Read a.csv and report rows"))
        };
        assert!(validate(valid.clone()).is_ok());
        for (path, replacement) in [
            ("/version", json!(2)),
            ("/operations/0/op", json!("shell")),
            ("/operations/0/args/0", json!("$enough")),
            ("/operations/0/args/0", json!("@source.unseen.csv")),
            ("/assertions/0/args/1", json!(44)),
            ("/assertions/0/id", json!("n")),
            ("/assertions/0/op", json!("add")),
        ] {
            let mut mutant = valid.clone();
            *mutant.pointer_mut(path).unwrap() = replacement;
            assert!(validate(mutant).is_err(), "{path}");
        }
    }
    #[test]
    fn scoped_amendments_require_explicit_chain() {
        let mut docs = json!([{"id":"base","entity":"Acme","field":"notice","unit":"day","effectiveDate":"2025-01-01","value":30},{"id":"change","supersedes":"base","entity":"Acme","field":"notice","unit":"day","effectiveDate":"2026-01-01","value":60}]);
        assert_eq!(
            effective(docs.as_array().unwrap(), "2025-12-31").unwrap()["value"],
            30
        );
        assert_eq!(
            effective(docs.as_array().unwrap(), "2026-01-01").unwrap()["value"],
            60
        );
        for (k, bad) in [
            ("entity", "Other"),
            ("supersedes", "missing"),
            ("scope", "business"),
            ("unit", "hour"),
            ("effectiveDate", "2025-01-01"),
        ] {
            let mut mutated = docs.clone();
            mutated[1][k] = json!(bad);
            assert!(effective(mutated.as_array().unwrap(), "2026-01-01").is_none());
        }
        docs[0]["supersedes"] = json!(4);
        assert!(effective(docs.as_array().unwrap(), "2026-01-01").is_none());
    }
    #[test]
    fn unknown_is_not_false_or_a_success() {
        assert_eq!(evaluate("divide", &[json!(1), json!(0)]), None);
        assert_eq!(evaluate("ne", &[json!("missing"), json!(1)]), None);
        assert_eq!(
            evaluate("eq", &[json!("2.00"), json!(2)]),
            Some(json!(true))
        );
        assert_eq!(evaluate("sum", &[json!([])]), None);
        assert_eq!(document("x.csv", "x,x\n1,2"), None);
        assert_eq!(document("x.json", r#"{"x":2,"x":3}"#), None);
    }
}

#[test]
fn five_domain_mutations_are_rejected() {
    let raw = include_str!("../../benchmarks/adaptive/business-v1.json");
    let catalog: V = serde_json::from_str(raw).unwrap();
    let cases = [
        (
            "professional",
            json!({"sales.csv":[{"amount":"12","refund":"2","status":"ok"},{"amount":"50","refund":"0","status":"cancelled"}]}),
            json!({"net":10}),
        ),
        (
            "legal",
            json!({"contract.json":[{"id":"a","entity":"Alpha","effectiveDate":"2025-03-01","field":"notice","value":30}],"amendment.json":[{"id":"b","supersedes":"a","entity":"Alpha","effectiveDate":"2026-03-01","field":"notice","value":60}]}),
            json!({"notice":60,"clause":"b"}),
        ),
        (
            "office",
            json!({"rows.csv":[{"kind":"detail","amount":"20","sheet":"Main"},{"kind":"total","amount":"20","sheet":"Main"},{"kind":"detail","amount":"4","sheet":"Hidden"}]}),
            json!({"sheets":2,"total":24}),
        ),
        (
            "web",
            json!({"before.json":{"quantity":9},"after.json":{"quantity":3}}),
            json!({"change":-6}),
        ),
        (
            "code",
            json!({"results.json":[{"status":"passed"},{"status":"failed"}]}),
            json!({"tests":2,"failures":1}),
        ),
    ];
    for (family, docs, answer) in cases {
        let program: Program =
            serde_json::from_value(catalog["workflows"][family]["verificationPlan"].clone())
                .unwrap();
        program.validate(None).unwrap();
        let docs = serde_json::from_value(docs).unwrap();
        let check = |a: &V| {
            let mut r = Results::default();
            program.run(&docs, a, &mut r);
            r.error()
        };
        assert_eq!(check(&answer), None, "{family}");
        for key in answer.as_object().unwrap().keys() {
            let mut mutant = answer.clone();
            mutant[key] = json!(999);
            assert!(check(&mutant).is_some(), "{family} {key}");
            mutant.as_object_mut().unwrap().remove(key);
            assert_eq!(check(&mutant), Some("RULE_UNKNOWN"), "{family} {key}");
        }
    }
}

#[test]
fn operation_types_and_boundaries() {
    let run = |op: &str, args: V| evaluate(op, args.as_array().unwrap());
    for (op, inputs, expected) in [
        (
            "group_sum",
            json!([[{"k":"a","v":"0.1"},{"k":"a","v":"0.2"}],"k","v"]),
            json!({"a":"0.3"}),
        ),
        ("percentage", json!([1, 4]), json!("25")),
        ("variance_pct", json!([80, 100]), json!("-20")),
        ("reconcile", json!(["0.1", "0.11", "0.01"]), json!(true)),
        ("median", json!([[4, 1, 2, 3]]), json!("2.5")),
        (
            "duration_days",
            json!(["2024-02-28", "2024-03-01"]),
            json!(2),
        ),
        ("quarter", json!(["2026-09-01"]), json!(3)),
        ("implies", json!([true, false]), json!(false)),
        (
            "required_fields",
            json!([{"a":false},["a","b"]]),
            json!(false),
        ),
        ("subset", json!([[1, 2], [3, 2, 1]]), json!(true)),
        ("unique", json!([[1, 1]]), json!(false)),
    ] {
        assert_eq!(run(op, inputs), Some(expected), "{op}")
    }
    for (op, inputs) in [
        ("or", json!([true, "no"])),
        ("and", json!([false, 1])),
        ("divide", json!([3, 0])),
        ("add", json!(["79228162514264337593543950335", 1])),
    ] {
        assert_eq!(run(op, inputs), None, "{op}");
    }
}
