//! Parsing GQL into the syntax tree: one test per part of the grammar, and where errors point.

use proxima_gql::lexical_parser::ast::*;
use proxima_gql::lexical_parser::parse;


fn query(text: &str) -> Query {
    parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}


/// The elements of the first path pattern of the first `MATCH`.
fn elements(text: &str) -> Vec<Element> {
    query(text).matches[0].patterns[0].path.elements.clone()
}


fn node(element: &Element) -> &NodePattern {
    match element {
        Element::Node(n) => n,
        other => panic!("expected a node, found {other:?}"),
    }
}


fn link(element: &Element) -> &LinkPattern {
    match element {
        Element::Link(l) => l,
        other => panic!("expected a link, found {other:?}"),
    }
}


fn label(text: &str) -> LabelExpr {
    LabelExpr::Label(name(text))
}


/// A name to compare with, ignoring where it was written.
fn name(text: &str) -> Name {
    Name {
        text: text.to_string(),
        start: 0,
        end: 0,
    }
}


fn same_label(found: &LabelExpr, wanted: &LabelExpr) -> bool {
    match (found, wanted) {
        (LabelExpr::Label(a), LabelExpr::Label(b)) => a.text == b.text,
        (LabelExpr::Any, LabelExpr::Any) => true,
        (LabelExpr::Or(a), LabelExpr::Or(b)) | (LabelExpr::And(a), LabelExpr::And(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_label(x, y))
        }
        (LabelExpr::Not(a), LabelExpr::Not(b)) => same_label(a, b),
        _ => false,
    }
}


#[test]
fn a_node_with_a_label_and_a_key() {
    let found = elements("MATCH (a:User {nodeId: 101}) RETURN a");
    let a = node(&found[0]);

    assert_eq!(a.variable.as_ref().unwrap().text, "a");
    assert!(same_label(a.labels.as_ref().unwrap(), &label("User")));
    assert_eq!(a.properties[0].0.text, "nodeId");
    assert_eq!(a.properties[0].1, Expr::Literal(Literal::Integer(101)));
}


#[test]
fn links_point_the_way_their_arrows_do() {
    let found = elements("MATCH (a)-[:FOLLOWS]->(b)<-[:USES]-(c)-[:SEEN_AT]-(d) RETURN a");

    assert_eq!(link(&found[1]).direction, Direction::Right);
    assert_eq!(link(&found[3]).direction, Direction::Left);
    assert_eq!(link(&found[5]).direction, Direction::Either);
    assert_eq!(found.len(), 7);
}


#[test]
fn abbreviated_links_have_no_brackets() {
    let found = elements("MATCH (a)->(b)<-(c)-(d) RETURN a");

    assert_eq!(link(&found[1]).direction, Direction::Right);
    assert_eq!(link(&found[3]).direction, Direction::Left);
    assert_eq!(link(&found[5]).direction, Direction::Either);
    assert!(link(&found[1]).labels.is_none());
}


#[test]
fn quantifiers_in_every_spelling() {
    let cases = [
        ("{1,4}", 1, Some(4)),
        ("{3}", 3, Some(3)),
        ("{2,}", 2, None),
        ("{,5}", 0, Some(5)),
        ("*", 0, None),
        ("+", 1, None),
    ];

    for (written, min, max) in cases {
        let found = elements(&format!("MATCH (a)-[:FOLLOWS]->{written}(b) RETURN b"));

        assert_eq!(
            link(&found[1]).quantifier,
            Some(Quantifier { min, max }),
            "{written}"
        );
    }
}


#[test]
fn a_repeat_whose_most_is_below_its_least_is_refused() {
    assert!(parse("MATCH (a)-[:FOLLOWS]->{4,2}(b) RETURN b").is_err());
}


#[test]
fn label_expressions() {
    let found =
        elements("MATCH (a:User|Device)-[:FOLLOWS|LIKES]->(b:!Banned)-[:%]->(c:A&(B|C)) RETURN a");

    assert!(same_label(
        node(&found[0]).labels.as_ref().unwrap(),
        &LabelExpr::Or(vec![label("User"), label("Device")])
    ));
    assert!(same_label(
        link(&found[1]).labels.as_ref().unwrap(),
        &LabelExpr::Or(vec![label("FOLLOWS"), label("LIKES")])
    ));
    assert!(same_label(
        node(&found[2]).labels.as_ref().unwrap(),
        &LabelExpr::Not(Box::new(label("Banned")))
    ));
    assert!(same_label(
        link(&found[3]).labels.as_ref().unwrap(),
        &LabelExpr::Any
    ));
    assert!(same_label(
        node(&found[4]).labels.as_ref().unwrap(),
        &LabelExpr::And(vec![
            label("A"),
            LabelExpr::Or(vec![label("B"), label("C")])
        ])
    ));
}


#[test]
fn is_works_like_a_colon() {
    let found = elements("MATCH (a IS User) RETURN a");

    assert!(same_label(
        node(&found[0]).labels.as_ref().unwrap(),
        &label("User")
    ));
}


#[test]
fn filters_inside_nodes_links_and_groups() {
    let text = "MATCH (a:User WHERE a.spent > 100)((x)-[r:FOLLOWS WHERE r.since >= 2020]->(y) WHERE y.status = 'active'){1,4}(b) RETURN b";
    let found = elements(text);

    assert!(node(&found[0]).filter.is_some());

    let Element::Group(group) = &found[1] else {
        panic!("expected a group, found {:?}", found[1]);
    };

    assert_eq!(
        group.quantifier,
        Some(Quantifier {
            min: 1,
            max: Some(4)
        })
    );
    assert!(group.filter.is_some());
    assert!(link(&group.path.elements[1]).filter.is_some());
    assert_eq!(found.len(), 3);
}


#[test]
fn shortest_path_searches() {
    let cases = [
        ("ANY SHORTEST", Search::AnyShortest),
        ("ALL SHORTEST", Search::AllShortest),
        ("SHORTEST 3", Search::Shortest(3)),
        ("ANY", Search::Any),
        ("ALL", Search::All),
    ];

    for (written, search) in cases {
        let found = query(&format!("MATCH p = {written} (a)-[]->{{1,6}}(b) RETURN p"));
        let pattern = &found.matches[0].patterns[0];

        assert_eq!(pattern.search, Some(search), "{written}");
        assert_eq!(pattern.variable.as_ref().unwrap().text, "p");
    }
}


#[test]
fn where_with_and_or_not_and_null() {
    let found = query(
        "MATCH (a)-[]->(b) WHERE b <> a AND (b.status = 'active' OR NOT b.banned) AND b.email IS NOT NULL RETURN b",
    );
    let filter = found.matches[0].filter.as_ref().unwrap();

    // AND binds tighter than OR, and both group to the left: ((b <> a AND (…)) AND (b.email IS NOT NULL)).
    let Expr::And(left, right) = filter else {
        panic!("expected AND at the top, found {filter:?}");
    };

    assert!(matches!(**right, Expr::IsNull { negated: true, .. }));
    assert!(matches!(**left, Expr::And(..)));
}


#[test]
fn values_of_every_kind() {
    let found = query(
        "MATCH (a {n: -3, f: 1.5, t: 'x', y: true, z: null, d: DATE '2024-03-05', p: $id}) RETURN a",
    );
    let properties = &node(&found.matches[0].patterns[0].path.elements[0]).properties;
    let values: Vec<&Expr> = properties.iter().map(|(_, v)| v).collect();

    assert_eq!(
        *values[0],
        Expr::Negate(Box::new(Expr::Literal(Literal::Integer(3))))
    );
    assert_eq!(*values[1], Expr::Literal(Literal::Float(1.5)));
    assert_eq!(*values[2], Expr::Literal(Literal::Text("x".to_string())));
    assert_eq!(*values[3], Expr::Literal(Literal::Boolean(true)));
    assert_eq!(*values[4], Expr::Literal(Literal::Null));
    assert_eq!(
        *values[5],
        Expr::Literal(Literal::Date("2024-03-05".to_string()))
    );
    assert!(matches!(values[6], Expr::Parameter(p) if p.text == "id"));
}


#[test]
fn return_with_aliases_order_offset_and_limit() {
    let found = query(
        "MATCH (a)-[]->(b) RETURN DISTINCT b.status AS status, count(*) AS n ORDER BY n DESC, status OFFSET 10 LIMIT 20",
    );
    let returns = &found.returns;

    assert!(returns.distinct);
    assert_eq!(returns.items[1].alias.as_ref().unwrap().text, "n");
    assert!(matches!(
        &returns.items[1].expr,
        Expr::Call { star: true, .. }
    ));
    assert!(returns.order[0].descending);
    assert!(!returns.order[1].descending);
    assert_eq!((returns.offset, returns.limit), (Some(10), Some(20)));
}


#[test]
fn count_distinct() {
    let found = query("MATCH (a)-[]->(b) RETURN count(DISTINCT b)");

    assert!(
        matches!(&found.returns.items[0].expr, Expr::Call { distinct: true, star: false, args, .. } if args.len() == 1)
    );
}


#[test]
fn several_patterns_and_several_matches() {
    let found = query("MATCH (a)-[]->(b), (b)-[]->(c) MATCH (c)-[]->(d) RETURN d");

    assert_eq!(found.matches.len(), 2);
    assert_eq!(found.matches[0].patterns.len(), 2);
}


#[test]
fn keywords_ignore_case_and_backquotes_make_them_names() {
    let found = query("match (`match`:User) where `match`.x = 1 return `match`");
    let a = node(&found.matches[0].patterns[0].path.elements[0]);

    assert_eq!(a.variable.as_ref().unwrap().text, "match");
}


#[test]
fn names_remember_where_they_were_written() {
    let found = elements("MATCH (a:User) RETURN a");
    let LabelExpr::Label(user) = node(&found[0]).labels.clone().unwrap() else {
        panic!("expected one label");
    };

    assert_eq!((user.start, user.end), (9, 13));
}


#[test]
fn errors_point_at_the_problem() {
    let cases = [
        ("RETURN a", 0),
        ("MATCH (a RETURN a", 9),
        ("MATCH (a)-[:FOLLOWS(b) RETURN b", 19),
        ("MATCH (a) RETURN", 16),
        ("MATCH (a) RETURN a LIMIT ten", 25),
        ("MATCH (a) RETURN a extra", 19),
    ];

    for (text, at) in cases {
        let error = parse(text).unwrap_err();

        assert_eq!(error.at, at, "{text}: {error}");
    }
}
