//! Dense, explicit identifier newtypes.
//!
//! Identifiers are `u32` values. Builders and parsers are responsible for
//! rejecting zero-sized or excessive sets; the newtypes prevent accidentally
//! mixing a bus with a line at compile time.

use std::fmt;

macro_rules! id_type {
    ($name:ident, $label:literal) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            /// Construct an identifier from a raw value.
            pub const fn from_raw(value: u32) -> Self {
                Self(value)
            }

            /// Return the raw value.
            pub const fn raw(self) -> u32 {
                self.0
            }

            /// Construct from a zero-based collection index.
            pub fn from_index(index: usize) -> Option<Self> {
                if index > u32::MAX as usize {
                    None
                } else {
                    Some(Self(index as u32))
                }
            }

            /// Return a zero-based index, if the value fits in `usize`.
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($label, "{}"), self.0)
            }
        }
    };
}

id_type!(BusId, "B");
id_type!(LineId, "L");
id_type!(TransformerId, "T");
id_type!(GeneratorId, "G");
id_type!(LoadId, "D");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        let id = BusId::from_index(42).expect("fits");
        assert_eq!(id.raw(), 42);
        assert_eq!(id.index(), 42);
        assert_eq!(id.to_string(), "B42");
        assert_eq!(LineId::from_raw(7).to_string(), "L7");
    }

    #[test]
    fn ids_are_distinct_types() {
        // Compile-time separation is the point; this runtime assertion checks
        // that formatting differs as an observable proxy.
        assert_ne!(
            BusId::from_raw(1).to_string(),
            LineId::from_raw(1).to_string()
        );
    }
}
