use crate::token::ResourceToken;
use dashmap::DashMap;
use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "std")]
thread_local! {
    static CURRENT_ACTOR_ID: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static CURRENT_EPOCH_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(feature = "std")]
pub fn set_current_actor_id(id: Option<u64>) {
    CURRENT_ACTOR_ID.with(|cell| cell.set(id));
}

#[cfg(feature = "std")]
pub fn get_current_actor_id() -> Option<u64> {
    CURRENT_ACTOR_ID.with(|cell| cell.get())
}

#[cfg(feature = "std")]
pub fn set_current_epoch_id(id: u64) {
    CURRENT_EPOCH_ID.with(|cell| cell.set(id));
}

#[cfg(feature = "std")]
pub fn get_current_epoch_id() -> u64 {
    CURRENT_EPOCH_ID.with(|cell| cell.get())
}

#[cfg(not(feature = "std"))]
pub fn set_current_actor_id(_id: Option<u64>) {}

#[cfg(not(feature = "std"))]
pub fn get_current_actor_id() -> Option<u64> {
    None
}

#[cfg(not(feature = "std"))]
pub fn set_current_epoch_id(_id: u64) {}

#[cfg(not(feature = "std"))]
pub fn get_current_epoch_id() -> u64 {
    0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceState {
    Open,
    Closed,
}

/// The Global Resource Registry (Olubode - The Gatekeeper)
///
/// Stores system resources (Files, Sockets, DB Connections) safely across threads.
/// Users hold `ResourceToken` (IDs) while the actual resource lives here.
///
/// "The key to the door is not the house itself."
pub struct ResourceRegistry {
    // We store Arc<dyn Any + Send + Sync> to allow downcasting to concrete types
    resources: DashMap<u64, Arc<dyn Any + Send + Sync>>,
    // Map resource ID -> Owner Actor ID (0 = global/unowned)
    owners: DashMap<u64, u64>,
    // Map resource ID -> Owning Ẹbọ epoch/scope ID (0 = root VM scope)
    scopes: DashMap<u64, u64>,
    counter: AtomicU64,
}

impl std::fmt::Debug for ResourceRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResourceRegistry")
            .field("resources_count", &self.resources.len())
            .field("owners", &self.owners)
            .field("counter", &self.counter)
            .finish()
    }
}

impl ResourceRegistry {
    pub fn new() -> Self {
        Self {
            resources: DashMap::new(),
            owners: DashMap::new(),
            scopes: DashMap::new(),
            counter: AtomicU64::new(1), // Start IDs at 1, 0 is reserved/null
        }
    }
}

impl Default for ResourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceRegistry {
    /// Register a new resource and get a token
    pub fn register<T: Any + Send + Sync>(&self, resource: T) -> ResourceToken {
        let id = self.counter.fetch_add(1, Ordering::SeqCst);
        self.resources.insert(id, Arc::new(resource));

        let owner = get_current_actor_id().unwrap_or(0);
        self.owners.insert(id, owner);
        self.scopes.insert(id, get_current_epoch_id());

        ResourceToken(id)
    }

    /// Set the owner of a resource token
    pub fn set_owner(&self, token: ResourceToken, owner_id: u64) {
        self.owners.insert(token.0, owner_id);
    }

    /// Check if a resource token is owned by the given actor_id (or is global)
    pub fn check_owner(&self, token: ResourceToken, actor_id: u64) -> bool {
        if let Some(r) = self.owners.get(&token.0) {
            let owner = *r.value();
            owner == 0 || owner == actor_id
        } else {
            false
        }
    }

    /// Get a strong reference to a resource by token
    /// Returns None if token is invalid, type mismatch, or ownership check fails
    pub fn get<T: Any + Send + Sync>(&self, token: ResourceToken) -> Option<Arc<T>> {
        if get_current_actor_id().is_some_and(|actor_id| !self.check_owner(token, actor_id)) {
            return None;
        }

        // Retrieve generic Arc from map
        if let Some(resource_ref) = self.resources.get(&token.0) {
            // Clone the Arc (cheap increment)
            let arc_clone = resource_ref.value().clone();
            // Attempt downcast
            arc_clone.downcast::<T>().ok()
        } else {
            None // Not found
        }
    }

    /// Remove/Close a resource (Sacrifice)
    pub fn close(&self, token: ResourceToken) -> bool {
        self.owners.remove(&token.0);
        self.scopes.remove(&token.0);
        self.resources.remove(&token.0).is_some()
    }

    /// Remove/Close a resource only if it matches concrete type `T`.
    pub fn close_typed<T: Any + Send + Sync>(&self, token: ResourceToken) -> bool {
        let matches = self
            .resources
            .get(&token.0)
            .is_some_and(|r| r.value().is::<T>());
        if !matches {
            return false;
        }
        self.owners.remove(&token.0);
        self.scopes.remove(&token.0);
        self.resources.remove(&token.0).is_some()
    }

    /// Current lifecycle state of `token`.
    pub fn state(&self, token: ResourceToken) -> ResourceState {
        if self.resources.contains_key(&token.0) {
            ResourceState::Open
        } else {
            ResourceState::Closed
        }
    }

    /// Transfer ownership of a live resource to another Ẹbọ scope ID (e.g. outer scope on return).
    pub fn move_to_scope(&self, token: ResourceToken, new_scope: u64) -> bool {
        if !self.resources.contains_key(&token.0) {
            return false;
        }
        self.scopes.insert(token.0, new_scope);
        true
    }

    /// Close every resource still owned by `scope_id`. Continues closing remaining
    /// handles even if individual entries are already gone.
    pub fn close_scope(&self, scope_id: u64) -> usize {
        let ids: Vec<u64> = self
            .scopes
            .iter()
            .filter_map(|e| (*e.value() == scope_id).then_some(*e.key()))
            .collect();
        let mut closed = 0;
        for id in ids {
            if self.close(ResourceToken(id)) {
                closed += 1;
            }
        }
        closed
    }

    /// Close all remaining resources owned by `actor_id` (or all resources when `None`).
    pub fn close_all_for_actor(&self, actor_id: Option<u64>) -> usize {
        let ids: Vec<u64> = self
            .owners
            .iter()
            .filter_map(|e| match actor_id {
                Some(id) if *e.value() == id => Some(*e.key()),
                None => Some(*e.key()),
                _ => None,
            })
            .collect();
        let mut closed = 0;
        for id in ids {
            if self.close(ResourceToken(id)) {
                closed += 1;
            }
        }
        closed
    }

    /// Check if a resource token is registered/alive (laaye)
    pub fn contains(&self, token: ResourceToken) -> bool {
        self.resources.contains_key(&token.0)
    }

    /// Take ownership of a resource, removing it from this registry
    pub fn take(&self, token: ResourceToken) -> Option<Arc<dyn Any + Send + Sync>> {
        self.owners.remove(&token.0);
        self.scopes.remove(&token.0);
        self.resources.remove(&token.0).map(|(_, v)| v)
    }

    /// Insert a raw resource into this registry (used for actor transfers)
    pub fn insert_raw(
        &self,
        token: ResourceToken,
        resource: Arc<dyn Any + Send + Sync>,
        owner_id: u64,
    ) {
        self.resources.insert(token.0, resource);
        self.owners.insert(token.0, owner_id);
        self.scopes.insert(token.0, get_current_epoch_id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockFile {
        path: String,
    }

    #[test]
    fn test_registry_flow() {
        let registry = ResourceRegistry::new();
        let file = MockFile {
            path: "test.txt".to_string(),
        };
        let token = registry.register(file);

        // Access valid
        let retrieved = registry.get::<MockFile>(token);
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().path, "test.txt");

        // Wrong-type close must fail and preserve resource
        assert!(!registry.close_typed::<String>(token));
        assert_eq!(registry.state(token), ResourceState::Open);

        // Typed close succeeds; double-close returns false
        assert!(registry.close_typed::<MockFile>(token));
        assert_eq!(registry.state(token), ResourceState::Closed);
        assert!(!registry.close_typed::<MockFile>(token));
        assert!(registry.get::<MockFile>(token).is_none());
    }

    #[test]
    fn test_scope_cleanup_and_move() {
        let registry = ResourceRegistry::new();
        set_current_epoch_id(10);
        let stayed = registry.register(MockFile {
            path: "stayed.txt".into(),
        });
        let moved = registry.register(MockFile {
            path: "moved.txt".into(),
        });
        assert!(registry.move_to_scope(moved, 0));

        assert_eq!(registry.close_scope(10), 1);
        assert_eq!(registry.state(stayed), ResourceState::Closed);
        assert_eq!(registry.state(moved), ResourceState::Open);

        set_current_epoch_id(0);
        assert_eq!(registry.close_all_for_actor(None), 1);
        assert_eq!(registry.state(moved), ResourceState::Closed);
    }
}
