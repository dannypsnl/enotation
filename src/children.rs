use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use crate::syntax::{ENotation, ObjectEntry, Span, Spanned};
use crate::value::Value;

macro_rules! child_collection {
    ($name:ident, $inner:ty, $($derive:ident),*) => {
        #[derive(Debug, Clone, Default, $($derive),*)]
        pub struct $name($inner);

        impl $name {
            pub fn into_inner(mut self) -> $inner {
                std::mem::take(&mut self.0)
            }
        }

        impl Deref for $name {
            type Target = $inner;

            fn deref(&self) -> &$inner {
                &self.0
            }
        }

        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut $inner {
                &mut self.0
            }
        }

        impl From<$inner> for $name {
            fn from(inner: $inner) -> Self {
                Self(inner)
            }
        }

        impl<Item> FromIterator<Item> for $name
        where
            $inner: FromIterator<Item>,
        {
            fn from_iter<Items: IntoIterator<Item = Item>>(items: Items) -> Self {
                Self(items.into_iter().collect())
            }
        }

        impl IntoIterator for $name {
            type Item = <$inner as IntoIterator>::Item;
            type IntoIter = <$inner as IntoIterator>::IntoIter;

            fn into_iter(self) -> Self::IntoIter {
                self.into_inner().into_iter()
            }
        }

        impl<'collection> IntoIterator for &'collection $name {
            type Item = <&'collection $inner as IntoIterator>::Item;
            type IntoIter = <&'collection $inner as IntoIterator>::IntoIter;

            fn into_iter(self) -> Self::IntoIter {
                self.0.iter()
            }
        }
    };
}

macro_rules! boxed_child {
    ($name:ident, $inner:ty, $placeholder:expr, $($derive:ident),*) => {
        #[derive(Debug, Clone, $($derive),*)]
        pub struct $name(Box<$inner>);

        impl $name {
            pub fn new(inner: $inner) -> Self {
                Self(Box::new(inner))
            }

            pub fn into_inner(mut self) -> $inner {
                self.take()
            }

            fn take(&mut self) -> $inner {
                std::mem::replace(&mut *self.0, $placeholder)
            }
        }

        impl Deref for $name {
            type Target = $inner;

            fn deref(&self) -> &$inner {
                &self.0
            }
        }

        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut $inner {
                &mut self.0
            }
        }

        impl From<$inner> for $name {
            fn from(inner: $inner) -> Self {
                Self::new(inner)
            }
        }
    };
}

child_collection!(Notations, Vec<Spanned<ENotation>>,);
child_collection!(ObjectEntries, Vec<ObjectEntry>,);
boxed_child!(
    BoxedNotation,
    Spanned<ENotation>,
    Spanned {
        span: Span { start: 0, end: 0 },
        value: ENotation::Boolean(false),
    },
);

child_collection!(Values, Vec<Value>, PartialEq, Eq, PartialOrd, Ord, Hash);
child_collection!(
    ValueSet,
    BTreeSet<Value>,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash
);
child_collection!(ValueMap, BTreeMap<String, Value>, PartialEq, Eq, PartialOrd, Ord, Hash);
boxed_child!(
    BoxedValue,
    Value,
    Value::Boolean(false),
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash
);

fn has_notation_children(notation: &Spanned<ENotation>) -> bool {
    matches!(
        notation.value,
        ENotation::List { .. }
            | ENotation::Vector { .. }
            | ENotation::Set { .. }
            | ENotation::Object { .. }
            | ENotation::Quoted { .. }
            | ENotation::Tagged { .. }
    )
}

fn dismantle_notations(mut pending: Vec<Spanned<ENotation>>) {
    while let Some(notation) = pending.pop() {
        match notation.value {
            ENotation::List {
                mut elements,
                mut entries,
                ..
            } => {
                pending.extend(elements.0.drain(..).filter(has_notation_children));
                pending.extend(
                    entries
                        .0
                        .drain(..)
                        .map(|entry| entry.value)
                        .filter(has_notation_children),
                );
            }
            ENotation::Vector { mut elements, .. } | ENotation::Set { mut elements } => {
                pending.extend(elements.0.drain(..).filter(has_notation_children))
            }
            ENotation::Object { mut entries } => pending.extend(
                entries
                    .0
                    .drain(..)
                    .map(|entry| entry.value)
                    .filter(has_notation_children),
            ),
            ENotation::Quoted { mut notation, .. } | ENotation::Tagged { mut notation, .. } => {
                let quoted = notation.take();
                if has_notation_children(&quoted) {
                    pending.push(quoted);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Notations {
    fn drop(&mut self) {
        if self.0.iter().any(has_notation_children) {
            self.0.retain(has_notation_children);
            dismantle_notations(std::mem::take(&mut self.0));
        }
    }
}

impl Drop for ObjectEntries {
    fn drop(&mut self) {
        if self
            .0
            .iter()
            .any(|entry| has_notation_children(&entry.value))
        {
            dismantle_notations(
                self.0
                    .drain(..)
                    .map(|entry| entry.value)
                    .filter(has_notation_children)
                    .collect(),
            );
        }
    }
}

impl Drop for BoxedNotation {
    fn drop(&mut self) {
        if has_notation_children(&self.0) {
            dismantle_notations(vec![self.take()]);
        }
    }
}

fn has_value_children(value: &Value) -> bool {
    matches!(
        value,
        Value::List { .. }
            | Value::Vector(_)
            | Value::Set(_)
            | Value::Object(_)
            | Value::Tagged { .. }
    )
}

fn dismantle_values(mut pending: Vec<Value>) {
    while let Some(value) = pending.pop() {
        match value {
            Value::List {
                mut elements,
                mut entries,
            } => {
                pending.extend(elements.0.drain(..).filter(has_value_children));
                pending.extend(
                    std::mem::take(&mut entries.0)
                        .into_values()
                        .filter(has_value_children),
                );
            }
            Value::Vector(mut elements) => {
                pending.extend(elements.0.drain(..).filter(has_value_children))
            }
            Value::Set(mut elements) => pending.extend(
                std::mem::take(&mut elements.0)
                    .into_iter()
                    .filter(has_value_children),
            ),
            Value::Object(mut entries) => pending.extend(
                std::mem::take(&mut entries.0)
                    .into_values()
                    .filter(has_value_children),
            ),
            Value::Tagged { mut value, .. } => {
                let quoted = value.take();
                if has_value_children(&quoted) {
                    pending.push(quoted);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Values {
    fn drop(&mut self) {
        if self.0.iter().any(has_value_children) {
            self.0.retain(has_value_children);
            dismantle_values(std::mem::take(&mut self.0));
        }
    }
}

impl Drop for ValueSet {
    fn drop(&mut self) {
        if self.0.iter().any(has_value_children) {
            dismantle_values(
                std::mem::take(&mut self.0)
                    .into_iter()
                    .filter(has_value_children)
                    .collect(),
            );
        }
    }
}

impl Drop for ValueMap {
    fn drop(&mut self) {
        if self.0.values().any(has_value_children) {
            dismantle_values(
                std::mem::take(&mut self.0)
                    .into_values()
                    .filter(has_value_children)
                    .collect(),
            );
        }
    }
}

impl Drop for BoxedValue {
    fn drop(&mut self) {
        if has_value_children(&self.0) {
            dismantle_values(vec![self.take()]);
        }
    }
}
