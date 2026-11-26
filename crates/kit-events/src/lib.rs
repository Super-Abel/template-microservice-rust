use serde::Deserialize;

const RAW: &str = include_str!("events.yaml");

#[derive(Debug, Deserialize)]
struct Catalog {
    published: Vec<String>,
    subscribed: Vec<Subscription>,
}

#[derive(Debug, Deserialize)]
struct Subscription {
    service: String,
    types: Vec<String>,
}

pub fn published_types() -> Vec<String> {
    load().published
}

pub fn assert_subscribed_subset() -> Result<(), String> {
    let catalog = load();
    let mut unknown = Vec::new();
    for subscription in catalog.subscribed {
        for event_type in subscription.types {
            if !catalog.published.iter().any(|item| item == &event_type) {
                unknown.push(format!("{}:{event_type}", subscription.service));
            }
        }
    }
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "subscribed types missing from published: {unknown:?}"
        ))
    }
}

fn load() -> Catalog {
    serde_yaml::from_str(RAW).expect("events.yaml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_created_is_published() {
        assert!(published_types()
            .iter()
            .any(|item| item == "app.sample.created.v1"));
        assert_subscribed_subset().unwrap();
    }
}
