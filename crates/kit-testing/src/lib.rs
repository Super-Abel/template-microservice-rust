#[derive(Clone, Debug)]
pub struct FrozenClock {
    pub instant: String,
}

impl FrozenClock {
    pub fn now(&self) -> &str {
        &self.instant
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_does_not_move() {
        let clock = FrozenClock {
            instant: "2026-01-01T00:00:00Z".into(),
        };
        assert_eq!(clock.now(), clock.now());
    }
}
