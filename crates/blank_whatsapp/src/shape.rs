//! What a function takes, read off its type: its fields, which of them are needed, and what
//! each may hold. An agent is told this, so it is written down nowhere else.

use std::fmt;

use serde::{
    Deserializer,
    de::{
        self, DeserializeOwned, DeserializeSeed, IntoDeserializer, MapAccess, SeqAccess, Visitor,
    },
    forward_to_deserialize_any,
};

/// What may stand in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Text,
    Number,
    YesNo,
    /// One of these words.
    OneOf(&'static [&'static str]),
    List(Box<Shape>),
    Fields(Vec<Field>),
    /// Names of the caller's own, such as the variables of a template, or anything at all.
    Free,
}

/// One field of a function, or of something in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub needed: bool,
    pub shape: Shape,
}

impl Shape {
    /// The shape of a type, leaving out some of its fields. A field inside another is named
    /// with both: `add.list`.
    pub fn of<T: DeserializeOwned>(without: &[&str]) -> Shape {
        let (mut shape, _) = look::<T>(without);
        for path in shape.paths() {
            // What can be left out is not needed.
            let without: Vec<&str> = without.iter().copied().chain([path.as_str()]).collect();
            if look::<T>(&without).1.is_err()
                && let Some(field) = shape.field(&path)
            {
                field.needed = true;
            }
        }
        shape
    }

    /// The fields here, also those of each thing in a list.
    pub fn fields(&self) -> &[Field] {
        match self {
            Shape::Fields(fields) => fields,
            Shape::List(inner) => inner.fields(),
            _ => &[],
        }
    }

    /// The names of all fields, each with those it stands in.
    pub fn paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        for field in self.fields() {
            paths.push(field.name.to_string());
            let inner = field.shape.paths().into_iter();
            paths.extend(inner.map(|path| inside(field.name, &path)));
        }
        paths
    }

    fn field(&mut self, path: &str) -> Option<&mut Field> {
        let (name, rest) = match path.split_once('.') {
            Some((name, rest)) => (name, Some(rest)),
            None => (path, None),
        };
        let fields = match self {
            Shape::Fields(fields) => fields,
            Shape::List(inner) => return inner.field(path),
            _ => return None,
        };
        let field = fields.iter_mut().find(|field| field.name == name)?;
        match rest {
            Some(rest) => field.shape.field(rest),
            None => Some(field),
        }
    }
}

/// Makes a value of the type out of nothing and sees what it asks for. It fails when a field
/// is missing that the type needs.
fn look<T: DeserializeOwned>(without: &[&str]) -> (Shape, Result<(), Unread>) {
    let mut found = Shape::Free;
    let read = T::deserialize(Look {
        found: &mut found,
        at: String::new(),
        without,
    });
    (found, read.map(drop))
}

/// A type could not be made out of nothing.
#[derive(Debug)]
struct Unread(String);

impl fmt::Display for Unread {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

impl std::error::Error for Unread {}

impl de::Error for Unread {
    fn custom<T: fmt::Display>(why: T) -> Unread {
        Unread(why.to_string())
    }
}

/// Gives a type whatever it asks for, and writes down what that was.
struct Look<'a> {
    found: &'a mut Shape,
    /// The names of the fields this stands in.
    at: String,
    without: &'a [&'a str],
}

impl Look<'_> {
    /// A list with so many things in it.
    fn list<'de, V: Visitor<'de>>(self, many: usize, visitor: V) -> Result<V::Value, Unread> {
        let mut inner = Shape::Free;
        let value = visitor.visit_seq(Things {
            left: many,
            found: &mut inner,
            at: self.at,
            without: self.without,
        });
        *self.found = Shape::List(Box::new(inner));
        value
    }
}

/// All numbers are one shape.
macro_rules! numbers {
    ($($name:ident)*) => {$(
        fn $name<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
            *self.found = Shape::Number;
            visitor.visit_u64(0)
        }
    )*};
}

impl<'de> Deserializer<'de> for Look<'_> {
    type Error = Unread;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        visitor.visit_str("")
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        *self.found = Shape::Text;
        visitor.visit_str("")
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        *self.found = Shape::YesNo;
        visitor.visit_bool(false)
    }

    numbers! {
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64
        deserialize_f32 deserialize_f64
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Unread> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        self.list(1, visitor)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        many: usize,
        visitor: V,
    ) -> Result<V::Value, Unread> {
        self.list(many, visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        names: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Unread> {
        let mut fields = Vec::new();
        let value = visitor.visit_map(Fields {
            names: names.iter(),
            fields: &mut fields,
            at: self.at,
            without: self.without,
        });
        *self.found = Shape::Fields(fields);
        value
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        words: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Unread> {
        *self.found = Shape::OneOf(words);
        let first = words.first().copied().unwrap_or_default();
        visitor.visit_enum(first.into_deserializer())
    }

    /// Names of the caller's own: there are none to go into.
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unread> {
        visitor.visit_map(de::value::MapDeserializer::new(std::iter::empty::<(
            &str,
            &str,
        )>()))
    }

    forward_to_deserialize_any! {
        i128 u128 char bytes byte_buf unit unit_struct tuple_struct identifier ignored_any
    }
}

/// The things in a list, all of one shape.
struct Things<'a> {
    left: usize,
    found: &'a mut Shape,
    at: String,
    without: &'a [&'a str],
}

impl<'de> SeqAccess<'de> for Things<'_> {
    type Error = Unread;

    fn next_element_seed<S: DeserializeSeed<'de>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, Unread> {
        let Some(left) = self.left.checked_sub(1) else {
            return Ok(None);
        };
        self.left = left;
        let inner = Look {
            found: self.found,
            at: self.at.clone(),
            without: self.without,
        };
        seed.deserialize(inner).map(Some)
    }
}

/// The fields of a type, one after the other.
struct Fields<'a> {
    names: std::slice::Iter<'static, &'static str>,
    fields: &'a mut Vec<Field>,
    at: String,
    without: &'a [&'a str],
}

impl<'de> MapAccess<'de> for Fields<'_> {
    type Error = Unread;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Unread> {
        for name in self.names.by_ref().copied() {
            if self.without.contains(&inside(&self.at, name).as_str()) {
                continue;
            }
            self.fields.push(Field {
                name,
                needed: false,
                shape: Shape::Free,
            });
            return seed.deserialize(name.into_deserializer()).map(Some);
        }
        Ok(None)
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Unread> {
        let Some(field) = self.fields.last_mut() else {
            return Err(de::Error::custom("a value without a name"));
        };
        seed.deserialize(Look {
            found: &mut field.shape,
            at: inside(&self.at, field.name),
            without: self.without,
        })
    }
}

/// The name of a field with those it stands in.
fn inside(at: &str, name: &str) -> String {
    match at {
        "" => name.to_string(),
        at => format!("{at}.{name}"),
    }
}
