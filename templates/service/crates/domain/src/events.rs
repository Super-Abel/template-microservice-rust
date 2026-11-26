//! Domain events. Their type string is declared in the `kit-events` catalog.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleCreated {
    pub event_id: String,
    pub sample_id: String,
    pub name: String,
}
