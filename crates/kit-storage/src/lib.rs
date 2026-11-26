use std::collections::HashMap;

pub trait ObjectStore {
    fn put(&mut self, key: &str, body: Vec<u8>);
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn delete(&mut self, key: &str);
}

#[derive(Default)]
pub struct MemoryStore {
    objects: HashMap<String, Vec<u8>>,
}

impl ObjectStore for MemoryStore {
    fn put(&mut self, key: &str, body: Vec<u8>) {
        self.objects.insert(key.to_owned(), body);
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.objects.get(key).cloned()
    }

    fn delete(&mut self, key: &str) {
        self.objects.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_then_delete() {
        let mut store = MemoryStore::default();
        store.put("a", b"hello".to_vec());
        assert_eq!(store.get("a").unwrap(), b"hello");
        store.delete("a");
        assert!(store.get("a").is_none());
    }
}
