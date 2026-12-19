//! # Ẹbọ - Sacrifice & Resource Management (v2 - Zero-Cost)
//!
//! RAII resource lifecycle management without global state.
//! Uses generics instead of trait objects for zero allocation overhead.
//!
//! ## Features
//! - `Ebo<F>` - Zero-cost RAII guard
//! - No global registries - explicit is better

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Zero-cost RAII guard that runs cleanup on drop.
///
/// # Example
/// ```rust,ignore
/// let file = std::fs::File::create("temp.txt")?;
/// let _guard = Ebo::new("tempfile", || std::fs::remove_file("temp.txt").ok());
/// // file removed when guard drops
/// ```
pub struct Ebo<F: FnOnce()> {
    _name: &'static str,
    cleanup: ManuallyDrop<Option<F>>,
}

impl<F: FnOnce()> Ebo<F> {
    /// Create an Ẹbọ guard with named cleanup
    #[inline]
    pub fn new(name: &'static str, cleanup: F) -> Self {
        Ebo {
            _name: name,
            cleanup: ManuallyDrop::new(Some(cleanup)),
        }
    }

    /// Dismiss the guard - cleanup will NOT run
    #[inline]
    pub fn dismiss(mut self) {
        // SAFETY: We are taking ownership of the inner value and dropping it immediately.
        // We then forget `self` so that `Drop::drop` is not called, preventing a double free.
        unsafe {
            ManuallyDrop::drop(&mut self.cleanup);
        }
        std::mem::forget(self);
    }

    /// Run cleanup early and dismiss
    #[inline]
    pub fn sacrifice(mut self) {
        // SAFETY: We take the inner value to call it.
        // `self` is then forgotten, so `Drop::drop` will not run and we avoid double-taking/double-freeing.
        if let Some(cleanup) = unsafe { ManuallyDrop::take(&mut self.cleanup) } {
            cleanup();
        }
        std::mem::forget(self);
    }
}

impl<F: FnOnce()> Drop for Ebo<F> {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: `Drop::drop` is only called once. If `dismiss` or `sacrifice` were called,
        // `self` would have been forgotten and this code never reached.
        if let Some(cleanup) = unsafe { ManuallyDrop::take(&mut self.cleanup) } {
            cleanup();
        }
    }
}

/// Defer macro - Golang-style defer
///
/// # Example
/// ```rust,ignore
/// let mut file = File::create("temp.txt")?;
/// defer!(|| std::fs::remove_file("temp.txt"));
/// // cleanup runs at end of scope
/// ```
#[macro_export]
macro_rules! defer {
    ($cleanup:expr) => {
        let _ebo_guard = $crate::ebo::Ebo::new("defer", $cleanup);
    };
}

/// Ẹbọ Conserved Affine Fuel Budget.
///
/// Fuel is an affine resource: `split(amount)` atomically carves a slice out of
/// the parent budget for a child actor, and `Drop` refunds any unspent fuel
/// back to the parent's `refund_pool`. Total fuel across an entire actor tree
/// can never exceed the root budget, preventing fork bombs by construction.
#[derive(Debug)]
pub struct FuelBudget {
    remaining: u64,
    initial: u64,
    spent: u64,
    sub_tick_remainder: u64,
    parent_refund: Option<Arc<AtomicU64>>,
    refund_pool: Arc<AtomicU64>,
}

impl FuelBudget {
    /// Create a root fuel budget with `amount` units.
    pub fn new(amount: u64) -> Self {
        Self {
            remaining: amount,
            initial: amount,
            spent: 0,
            sub_tick_remainder: 0,
            parent_refund: None,
            refund_pool: Arc::new(AtomicU64::new(0)),
        }
    }

    #[inline]
    fn reclaim_refunds(&mut self) {
        let returned = self.refund_pool.swap(0, Ordering::AcqRel);
        if returned > 0 {
            self.remaining = self.remaining.saturating_add(returned);
        }
    }

    /// Consume `cost` units of fuel. Returns `Err((initial_budget, spent))` if exhausted.
    #[inline]
    pub fn consume(&mut self, cost: u64) -> Result<(), (u64, u64)> {
        if self.remaining < cost {
            self.reclaim_refunds();
        }
        if self.remaining >= cost {
            self.remaining -= cost;
            self.spent = self.spent.saturating_add(cost);
            Ok(())
        } else {
            Err((self.initial, self.spent))
        }
    }

    /// Consume `units` of sub-tick work at `scale` units per VM tick, carrying
    /// any remainder across calls so tiny foreign calls aren't rounded up to 1 tick each.
    #[inline]
    pub fn consume_sub_tick(&mut self, units: u64, scale: u64) -> Result<(), (u64, u64)> {
        if units == 0 || scale == 0 {
            return Ok(());
        }
        let total = self.sub_tick_remainder.saturating_add(units);
        let ticks = total / scale;
        self.sub_tick_remainder = total % scale;
        if ticks > 0 {
            self.consume(ticks)?;
        }
        Ok(())
    }

    /// Split `child_amount` units into an isolated child budget whose unspent
    /// fuel will be refunded to `self` on drop.
    pub fn split(&mut self, child_amount: u64) -> Option<Self> {
        self.reclaim_refunds();
        if self.remaining < child_amount {
            return None;
        }
        self.remaining -= child_amount;
        Some(Self {
            remaining: child_amount,
            initial: child_amount,
            spent: 0,
            sub_tick_remainder: 0,
            parent_refund: Some(Arc::clone(&self.refund_pool)),
            refund_pool: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Current available fuel (including pending child refunds).
    pub fn remaining(&self) -> u64 {
        self.remaining
            .saturating_add(self.refund_pool.load(Ordering::Acquire))
    }

    /// Total fuel directly consumed by this budget.
    pub fn spent(&self) -> u64 {
        self.spent
    }

    /// Initial budget granted to this instance.
    pub fn initial(&self) -> u64 {
        self.initial
    }
}

impl Drop for FuelBudget {
    fn drop(&mut self) {
        self.reclaim_refunds();
        if let Some(parent) = &self.parent_refund
            && self.remaining > 0
        {
            parent.fetch_add(self.remaining, Ordering::Release);
            self.remaining = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn test_ebo_runs_on_drop() {
        let ran = Rc::new(Cell::new(false));
        let ran_clone = ran.clone();
        {
            let _guard = Ebo::new("test", move || ran_clone.set(true));
        }
        assert!(ran.get());
    }

    #[test]
    fn test_ebo_dismiss() {
        let ran = Rc::new(Cell::new(false));
        let ran_clone = ran.clone();
        {
            let guard = Ebo::new("test", move || ran_clone.set(true));
            guard.dismiss();
        }
        assert!(!ran.get());
    }

    #[test]
    fn test_fuel_budget_conservation_and_refund() {
        let mut root = FuelBudget::new(100);
        assert!(root.consume(20).is_ok());
        assert_eq!(root.remaining(), 80);

        {
            let mut child = root.split(50).expect("split 50");
            assert_eq!(root.remaining(), 30);
            assert!(child.consume(15).is_ok());
            assert_eq!(child.remaining(), 35);
            // child drops here -> 35 refunded to root
        }

        assert_eq!(root.remaining(), 65);
        assert!(root.split(66).is_none(), "cannot create fuel from nothing");
        assert!(root.consume(65).is_ok());
        assert_eq!(root.consume(1), Err((100, 85)));
    }
}
