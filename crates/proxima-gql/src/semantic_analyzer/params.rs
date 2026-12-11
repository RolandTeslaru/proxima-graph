//! Parameter values: each request brings its own, so they're checked per request, against the types the query
//! expects (`CheckedQuery::parameters`).
//!
//! | The query expects | The value can be |
//! |---|---|
//! | a number (integer, long, double) | any number, as `a.age > 30.5` compares any two numbers |
//! | a string | text |
//! | a date, a timestamp | text written as one: `'2024-03-05'`, `'2024-03-05T10:00:00Z'` |
//! | a boolean | true or false |
//! | anything (`$x IS NULL`) | any value |
//!
//! NULL is a value of every type.

use std::collections::BTreeMap;

use proxima_core::property::PropertyKind;

use super::checked::CheckedQuery;
use super::error::{Code, TypeError};
use super::expr::{is_date, is_number, is_timestamp};
use super::warning::{Warning, WarningCode};


/// A parameter value, as a request gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    Null,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    Text(String),
}


/// Checks `values` against what `query` expects of each parameter. A value the query doesn't use is a warning.
pub fn check_parameters(
    query: &CheckedQuery,
    values: &BTreeMap<String, ParamValue>,
) -> Result<Vec<Warning>, TypeError> {
    for (name, parameter) in &query.parameters {
        let Some(value) = values.get(name) else {
            return Err(TypeError::new(
                Code::MissingParameter,
                format!("the query uses `${name}`, but the request gives it no value"),
                Some(parameter.at.clone()),
            ));
        };

        if let Some(kind) = parameter.expected
            && !fits(value, kind)
        {
            return Err(TypeError::new(
                Code::WrongType,
                format!(
                    "`${name}` must be {}, not {}",
                    wanted(kind),
                    described(value)
                ),
                Some(parameter.at.clone()),
            ));
        }
    }

    let unused = values
        .keys()
        .filter(|name| !query.parameters.contains_key(*name))
        .map(|name| {
            Warning::new(
                WarningCode::UnusedParameter,
                format!("the request gives `${name}`, but the query doesn't use it"),
                None,
            )
        })
        .collect();

    Ok(unused)
}


fn fits(value: &ParamValue, kind: PropertyKind) -> bool {
    match value {
        ParamValue::Null => true,
        ParamValue::Integer(_) | ParamValue::Float(_) => is_number(kind),
        ParamValue::Boolean(_) => kind == PropertyKind::Boolean,
        ParamValue::Text(text) => match kind {
            PropertyKind::String => true,
            PropertyKind::Date => is_date(text),
            PropertyKind::Timestamp => is_timestamp(text),
            _ => false,
        },
    }
}


fn wanted(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Integer | PropertyKind::Long | PropertyKind::Double => "a number",
        PropertyKind::String => "text",
        PropertyKind::Boolean => "true or false",
        PropertyKind::Date => "a date, like '2024-03-05'",
        PropertyKind::Timestamp => "a timestamp, like '2024-03-05T10:00:00Z'",
    }
}


fn described(value: &ParamValue) -> String {
    match value {
        ParamValue::Null => "null".to_string(),
        ParamValue::Boolean(b) => b.to_string(),
        ParamValue::Integer(n) => n.to_string(),
        ParamValue::Float(x) => x.to_string(),
        ParamValue::Text(text) => format!("'{text}'"),
    }
}
