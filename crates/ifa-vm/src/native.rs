use crate::bytecode::Bytecode;
use crate::error::IfaResult;
use crate::vm::IfaVM;
use ifa_types::IfaValue;
use ifa_types::value_union::FutureCell;

pub struct VmContext<'a> {
    pub vm: &'a mut IfaVM,
    pub bytecode: &'a Bytecode,
}

impl<'a> VmContext<'a> {
    pub fn spawn_task(&mut self, func: IfaValue, args: Vec<IfaValue>) -> IfaResult<IfaValue> {
        self.vm.spawn_task(func, args)
    }

    pub fn await_future(&mut self, cell: &FutureCell) -> IfaResult<IfaValue> {
        self.vm.await_future(
            &ifa_types::value_union::IfaValue::Future(cell.clone()),
            self.bytecode,
        )
    }

    pub fn await_value(&mut self, val: &IfaValue) -> IfaResult<IfaValue> {
        self.vm.await_future(val, self.bytecode)
    }

    pub fn poll_one_task(&mut self) -> IfaResult<bool> {
        self.vm.poll_one_task(self.bytecode)
    }

    pub fn resource_registry(&mut self) -> std::sync::Arc<ifa_types::registry::ResourceRegistry> {
        self.vm.resource_registry.clone()
    }

    /// Register a resource and bind its lifetime to the active `Ẹbọ` epoch (if any).
    ///
    /// When the innermost `Ẹbọ` epoch exits (normally or via unwind), the registry
    /// entry is automatically closed and its backing resource dropped.
    pub fn register_scoped_resource<T: std::any::Any + Send + Sync>(
        &mut self,
        resource: T,
    ) -> ifa_types::ResourceToken {
        let token = self.vm.resource_registry.register(resource);
        if let Some(&epoch_id) = self.vm.ctx.epoch_stack.last()
            && let Some(epoch) = self.vm.opon.get_epoch(epoch_id)
            && let Ok(mut cleanups) = epoch.cleanups.lock()
        {
            let registry = self.vm.resource_registry.clone();
            cleanups.push(Box::new(move || {
                registry.close(token);
            }));
        }
        token
    }

    /// Remaining fuel in the VM's `FuelBudget` (`None` if unlimited).
    pub fn remaining_fuel(&self) -> Option<u64> {
        self.vm.fuel.as_ref().map(|f| f.remaining())
    }

    /// Debit `cost` ticks from the VM's `FuelBudget` (no-op if unlimited).
    pub fn consume_fuel(&mut self, cost: u64) -> IfaResult<()> {
        if let Some(ref mut fuel) = self.vm.fuel {
            fuel.consume(cost).map_err(|(budget, spent)| {
                crate::error::IfaError::FuelExhausted { budget, spent }
            })?;
        }
        Ok(())
    }

    /// Debit `units` of sub-tick foreign execution at `scale` units per VM tick.
    pub fn consume_sub_tick_fuel(&mut self, units: u64, scale: u64) -> IfaResult<()> {
        if let Some(ref mut fuel) = self.vm.fuel {
            fuel.consume_sub_tick(units, scale)
                .map_err(|(budget, spent)| crate::error::IfaError::FuelExhausted {
                    budget,
                    spent,
                })?;
        }
        Ok(())
    }

    /// Mark the current `crossroads` call's return value as secret so `WitnessLog`
    /// redacts it to a SHA-256 commitment instead of storing plaintext.
    pub fn mark_secret_output(&mut self) {
        self.vm.witness_redact_next = true;
    }

    /// H2: Spawn a new isolated actor VM on an OS thread.
    /// The actor's bytecode is shared read-only from the parent VM's current bytecode.
    pub fn spawn_actor(&mut self, handler: IfaValue) -> IfaResult<IfaValue> {
        let bytecode = std::sync::Arc::new(self.bytecode.clone());
        let new_registry = self.vm.registry.as_ref().map(|r| r.clone_registry());
        let resource_registry = std::sync::Arc::new(ifa_types::registry::ResourceRegistry::new());
        let child_fuel = if let Some(ref mut parent_fuel) = self.vm.fuel {
            let slice = (parent_fuel.remaining() / 2).max(1);
            let split =
                parent_fuel
                    .split(slice)
                    .ok_or_else(|| ifa_types::IfaError::FuelExhausted {
                        budget: parent_fuel.initial(),
                        spent: parent_fuel.spent(),
                    })?;
            Some(split)
        } else {
            None
        };
        crate::actor::spawn_actor_with_fuel(
            handler,
            bytecode,
            self.vm.actor_table.clone(),
            new_registry,
            resource_registry,
            child_fuel,
        )
    }

    /// H2: Send a value to an actor. Non-blocking — returns error on full inbox.
    pub fn actor_send(&self, actor: &IfaValue, value: IfaValue) -> IfaResult<()> {
        crate::actor::actor_send(actor, value, &self.vm.resource_registry)
    }

    /// E1: Execute a closure or function synchronously on the VM
    pub fn call_value(&mut self, func: IfaValue, args: Vec<IfaValue>) -> IfaResult<IfaValue> {
        let val = self.vm.spawn_task(func, args)?;
        if let IfaValue::Future(cell) = val {
            self.vm.await_future(
                &ifa_types::value_union::IfaValue::Future(cell.clone()),
                self.bytecode,
            )
        } else {
            Ok(val)
        }
    }
}

/// Registry for finding and executing native Odù functions
pub trait OduRegistry: Send + Sync {
    /// Execute a function from a specific Odù domain
    ///
    /// # Arguments
    /// * `domain_id` - ID of the Odù domain (e.g. 0 for Ogbè, 1 for Oyẹ̀kú...)
    /// * `method_name` - Name of the method (canonical Yoruba or alias)
    /// * `args` - Arguments for the function
    fn call(
        &self,
        domain_id: u8,
        method_name: &str,
        args: Vec<IfaValue>,
        ctx: &mut VmContext,
    ) -> IfaResult<IfaValue>;

    /// Register a runtime Èèwọ̀ taboo pair (`source_domain -> target_domain`).
    fn register_taboo(&self, _source_domain: u8, _target_domain: u8) {}

    /// Clone the registry for child VMs
    fn clone_registry(&self) -> Box<dyn OduRegistry>;

    /// Check if the sandbox allows side effects for a specific domain.
    /// Used by the VM for direct opcodes (Print, Import, Store) that bypass `call`.
    #[inline]
    fn check_effect(&self, _domain_id: u8) -> IfaResult<()> {
        Ok(())
    }

    /// E6: Statically-dispatched fast path — integer domain + method ID, no string lookup.
    ///
    /// Default implementation decodes the method_id back to its canonical name and
    /// delegates to `call()`. Override this in the concrete registry to get a pure
    /// integer jump table with zero string overhead.
    ///
    /// Encoding mirrors `ifa_types::methods::resolve_method_id`:
    ///   method_id high byte = domain_id, low byte = method index within domain.
    #[inline]
    fn call_fast(
        &self,
        domain_id: u8,
        method_id: u16,
        args: Vec<IfaValue>,
        ctx: &mut VmContext,
    ) -> IfaResult<IfaValue> {
        let method_name = ifa_types::methods::method_name_from_id(domain_id, method_id)
            .unwrap_or("__unknown_method__");
        self.call(domain_id, method_name, args, ctx)
    }

    /// Execute a method on an object instance (Optional)
    fn call_method(
        &self,
        _object: &IfaValue,
        _method_idx: u16,
        _args: Vec<IfaValue>,
    ) -> IfaResult<IfaValue> {
        Err(crate::error::IfaError::Custom(
            "Method calls not implemented in registry".to_string(),
        ))
    }

    /// Import a module by path
    fn import(&self, _path: &str) -> IfaResult<IfaValue> {
        Err(crate::error::IfaError::Custom(
            "Imports not implemented in registry".to_string(),
        ))
    }
}
