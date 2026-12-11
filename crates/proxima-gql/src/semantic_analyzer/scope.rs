//! The symbol table: every variable the patterns bind, and the names that find them.

use std::collections::HashMap;
use std::ops::Range;

use proxima_core::link::LinkTypeId;
use proxima_core::node::{IndexVec, NodeTypeId};

use super::checked::{BoundVariable, Variable, VariableId};
use super::error::{Code, TypeError};
use crate::lexical_parser::ast::Name;


#[derive(Default)]
pub(crate) struct Scope {
    pub variables: IndexVec<VariableId, Variable>,
    by_name: HashMap<String, VariableId>,
}


impl Scope {
    /// The node variable a node pattern writes, with `types` the types its labels allow: a new one for a new name
    /// or no name, else the existing one, narrowed to the types both allow.
    pub fn node(
        &mut self,
        name: Option<&Name>,
        types: Vec<NodeTypeId>,
        at: Range<usize>,
    ) -> Result<VariableId, TypeError> {
        let Some(name) = name else {
            return Ok(self.declare(None, BoundVariable::Node { types }, at));
        };

        let Some(&v) = self.by_name.get(&name.text) else {
            return Ok(self.declare(Some(name), BoundVariable::Node { types }, at));
        };

        let BoundVariable::Node { types: known } = &mut self.variables[v].bound else {
            return Err(node_and_link(name));
        };

        known.retain(|t| types.contains(t));

        if known.is_empty() {
            return Err(TypeError::new(
                Code::NoNodeType,
                format!(
                    "`{}` is written twice with node types that share none",
                    name.text
                ),
                Some(at),
            ));
        }

        Ok(v)
    }


    /// The link variable of `-[r:…]->`: always a new one, since one link can't be two hops of a path.
    pub fn link(&mut self, name: &Name, types: Vec<LinkTypeId>) -> Result<VariableId, TypeError> {
        match self
            .by_name
            .get(&name.text)
            .map(|&v| &self.variables[v].bound)
        {
            None => Ok(self.declare(
                Some(name),
                BoundVariable::Link { types },
                name.start..name.end,
            )),
            Some(BoundVariable::Node { .. }) => Err(node_and_link(name)),
            Some(BoundVariable::Link { .. }) => Err(TypeError::new(
                Code::LinkVariableReused,
                format!(
                    "the link variable `{}` is written twice; each link pattern needs its own",
                    name.text
                ),
                Some(name.start..name.end),
            )),
        }
    }


    /// The variable `name` refers to.
    pub fn find(&self, name: &Name) -> Result<VariableId, TypeError> {
        self.by_name.get(&name.text).copied().ok_or_else(|| {
            TypeError::new(
                Code::UnknownVariable,
                format!("`{}` isn't bound by any pattern", name.text),
                Some(name.start..name.end),
            )
        })
    }


    fn declare(
        &mut self,
        name: Option<&Name>,
        bound: BoundVariable,
        at: Range<usize>,
    ) -> VariableId {
        let v = self.variables.push(Variable {
            name: name.map(|n| n.text.clone()),
            at,
            bound,
        });

        if let Some(name) = name {
            self.by_name.insert(name.text.clone(), v);
        }

        v
    }
}


fn node_and_link(name: &Name) -> TypeError {
    TypeError::new(
        Code::NodeAndLink,
        format!("`{}` names both a node and a link", name.text),
        Some(name.start..name.end),
    )
}
