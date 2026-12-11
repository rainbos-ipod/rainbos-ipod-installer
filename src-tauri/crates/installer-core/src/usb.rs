//! The USB identity a disk enumerates with.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
}
