//! Warnings about the query as a whole, once it's checked.

use proxima_core::node::{Id, IndexVec};

use super::checked::{CheckedExpr, CheckedOrder, CheckedPath, TypedExpr, Variable, VariableId};
use super::warning::{Warning, WarningCode};


/// Patterns that nothing links. Variables are linked when one path pattern holds both, or one condition reads both
/// (`WHERE a.age = b.age` joins them). Two groups that aren't linked match every pair: with 1,000 users and 1,000
/// devices, `MATCH (a:User), (d:Device)` is a million rows.
pub(crate) fn unlinked(
    variables: &IndexVec<VariableId, Variable>,
    paths: &[CheckedPath],
    filters: &[TypedExpr],
) -> Option<Warning> {
    let mut groups = Groups::new(variables.len());

    for path in paths {
        for hop in &path.hops {
            groups.join(path.start, hop.to);

            if let Some(link) = hop.link {
                groups.join(path.start, link);
            }
        }
    }

    for filter in filters {
        let mut read = Vec::new();

        variables_in(filter, &mut read);

        for pair in read.windows(2) {
            groups.join(pair[0], pair[1]);
        }
    }

    // The first variable of the first path stands for its group; the first variable not in that group, for another.
    let first = paths.first()?.start;
    let other = paths
        .iter()
        .map(|p| p.start)
        .find(|&v| groups.root(v) != groups.root(first))?;

    let name = |v: VariableId| match &variables[v].name {
        Some(name) => format!("`{name}`"),
        None => "the unnamed node".to_string(),
    };

    Some(Warning::new(
        WarningCode::UnlinkedPatterns,
        format!(
            "nothing links {} to {}, so every match of one is paired with every match of the other; link them with a \
             shared variable or a condition",
            name(first),
            name(other)
        ),
        Some(variables[other].at.clone()),
    ))
}


/// `LIMIT` or `OFFSET` with no `ORDER BY`.
pub(crate) fn limit_without_order(
    limit: Option<u64>,
    offset: Option<u64>,
    order: &[CheckedOrder],
) -> Option<Warning> {
    let cut = match (limit, offset) {
        (Some(_), _) => "LIMIT",
        (None, Some(_)) => "OFFSET",
        (None, None) => return None,
    };

    order.is_empty().then(|| {
        Warning::new(
            WarningCode::LimitWithoutOrder,
            format!(
                "{cut} without ORDER BY: which rows come back can change from one run to the next"
            ),
            None,
        )
    })
}


/// The variables an expression reads, in order.
fn variables_in(e: &TypedExpr, out: &mut Vec<VariableId>) {
    match &e.expr {
        CheckedExpr::Variable(v) | CheckedExpr::Property { variable: v, .. } => out.push(*v),
        CheckedExpr::Literal(_) | CheckedExpr::Parameter(_) => {}
        CheckedExpr::Compare(a, _, b) | CheckedExpr::And(a, b) | CheckedExpr::Or(a, b) => {
            variables_in(a, out);
            variables_in(b, out);
        }
        CheckedExpr::Not(a) | CheckedExpr::Negate(a) | CheckedExpr::IsNull { expr: a, .. } => {
            variables_in(a, out)
        }
        CheckedExpr::Count { arg, .. } => {
            if let Some(arg) = arg {
                variables_in(arg, out);
            }
        }
    }
}


/// Which variables are linked: each one points at another in its group, and following the pointers ends at the
/// group's root. (A union-find.)
struct Groups {
    parent: Vec<usize>,
}


impl Groups {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }


    fn root(&self, v: VariableId) -> usize {
        let mut at = v.index();

        while self.parent[at] != at {
            at = self.parent[at];
        }

        at
    }


    fn join(&mut self, a: VariableId, b: VariableId) {
        let (a, b) = (self.root(a), self.root(b));

        self.parent[a] = b;
    }
}
