use kit_core::{invalid_transition, name_required, version_conflict, DomainError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleStatus {
    Draft,
    Active,
}

impl SampleStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
        }
    }

    /// The only way a stored status becomes an aggregate state. `None` instead of a
    /// default: an adapter must report a row it cannot represent, not guess.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "draft" => Some(Self::Draft),
            "active" => Some(Self::Active),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub id: String,
    pub name: String,
    pub status: SampleStatus,
    pub version: u32,
}

impl Sample {
    pub fn create(id: impl Into<String>, name: &str) -> Result<Self, DomainError> {
        let cleaned = name.trim();
        if cleaned.is_empty() {
            return Err(name_required());
        }
        Ok(Self {
            id: id.into(),
            name: cleaned.to_owned(),
            status: SampleStatus::Draft,
            version: 1,
        })
    }

    pub fn rename(&mut self, name: &str, expected_version: u32) -> Result<(), DomainError> {
        self.assert_version(expected_version)?;
        let cleaned = name.trim();
        if cleaned.is_empty() {
            return Err(name_required());
        }
        self.name = cleaned.to_owned();
        self.version += 1;
        Ok(())
    }

    /// The version a caller must have read to write this aggregate again. `If-Match` and
    /// this check are the same rule seen from two sides.
    pub fn assert_version(&self, expected_version: u32) -> Result<(), DomainError> {
        if expected_version != self.version {
            return Err(version_conflict());
        }
        Ok(())
    }

    pub fn activate(&mut self) -> Result<(), DomainError> {
        if self.status != SampleStatus::Draft {
            return Err(invalid_transition());
        }
        self.status = SampleStatus::Active;
        self.version += 1;
        Ok(())
    }
}
