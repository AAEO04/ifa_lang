use std::cell::{Cell, RefCell};
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

/// Bacon-Rajan Cycle Collection Colors
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Color {
    Black = 0,
    White = 1,
    Gray = 2,
    Purple = 3,
    Red = 4, // Being dismantled
}

impl TryFrom<u8> for Color {
    type Error = ();

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Color::Black),
            1 => Ok(Color::White),
            2 => Ok(Color::Gray),
            3 => Ok(Color::Purple),
            4 => Ok(Color::Red),
            _ => Err(()),
        }
    }
}

pub type TraceCallback<'a> = &'a mut dyn FnMut(NonNull<CycleHeader>);

/// Trait for objects that can be traced by the cycle collector.
pub trait Trace {
    fn trace(&self, cb: TraceCallback);
}

/// The header attached to every cycle-collected allocation
#[repr(C)]
pub struct CycleHeader {
    pub strong: Cell<usize>,
    pub tracing_rc: Cell<usize>,
    pub borrow_state: Cell<isize>,
    pub color: Cell<u8>,
    pub buffered: Cell<bool>,

    // Virtual method table replacements (Type Erasure)
    pub trace_fn: fn(NonNull<CycleHeader>, TraceCallback),
    pub drop_data_fn: fn(NonNull<CycleHeader>),
    pub dealloc_fn: fn(NonNull<CycleHeader>),
}

/// The node stored on the heap containing the header and the payload
#[repr(C)]
pub struct CycleNode<T> {
    pub header: CycleHeader,
    pub data: ManuallyDrop<T>,
}

thread_local! {
    static SUSPECT_BUFFER: RefCell<Vec<NonNull<CycleHeader>>> = RefCell::new(Vec::with_capacity(256));
    static GC_ENABLED: Cell<bool> = const { Cell::new(true) };
}

/// Enable or disable periodic Bacon-Rajan cycle collection and suspect buffering on this thread.
pub fn set_gc_enabled(enabled: bool) {
    GC_ENABLED.with(|f| f.set(enabled));
}

/// Returns whether cycle collection is enabled on this thread.
pub fn is_gc_enabled() -> bool {
    GC_ENABLED.with(|f| f.get())
}

pub fn add_to_suspect_buffer(ptr: NonNull<CycleHeader>) {
    if !is_gc_enabled() {
        return;
    }
    SUSPECT_BUFFER.with(|buf| {
        buf.borrow_mut().push(ptr);
    });
}

/// Returns the current number of items in the suspect buffer for this thread.
pub fn suspect_count() -> usize {
    SUSPECT_BUFFER.with(|buf| buf.borrow().len())
}

/// A native cycle-collected reference-counted pointer.
/// Replaces `Arc<T>` for heap variants (`List`, `Map`, `Closure`) in the native VM.
///
/// `IfaGc<T>` is unconditionally `!Send` and `!Sync` via `PhantomData<*mut ()>`.
/// Because Bacon-Rajan cycle collection uses a thread-local `SUSPECT_BUFFER`, sending
/// `IfaGc` pointers across threads would corrupt thread-local state. Actor boundaries
/// must pass deep-copied `IfaShared` values instead of GC references.
pub struct IfaGc<T: Trace> {
    pub(crate) ptr: NonNull<CycleNode<T>>,
    _marker: PhantomData<*mut ()>, // Explicitly !Send and !Sync
}

// Removed unsafe impl Send/Sync for IfaGc
// IfaGc relies on a thread-local suspect buffer for Bacon-Rajan cycle collection.
// It is structurally unsafe to send it across threads. Actor boundaries must pass
// deep-copied values (IfaShared) instead of references.

impl<T: Trace> IfaGc<T> {
    /// Allocate a new object on the cycle-collected heap
    pub fn new(data: T) -> Self {
        let header = CycleHeader {
            strong: Cell::new(1),
            tracing_rc: Cell::new(0),
            borrow_state: Cell::new(0),
            color: Cell::new(Color::Black as u8),
            buffered: Cell::new(false),
            trace_fn: |ptr, cb| unsafe {
                let node = ptr.cast::<CycleNode<T>>().as_ref();
                node.data.trace(cb);
            },
            drop_data_fn: |ptr| unsafe {
                let mut node = ptr.cast::<CycleNode<T>>();
                ManuallyDrop::drop(&mut node.as_mut().data);
            },
            dealloc_fn: |ptr| unsafe {
                let node_ptr = ptr.cast::<CycleNode<T>>().as_ptr();
                let _ = Box::from_raw(node_ptr);
            },
        };

        let node = Box::new(CycleNode {
            header,
            data: ManuallyDrop::new(data),
        });

        let ptr = NonNull::new(Box::into_raw(node)).expect("Box allocation failed");

        Self {
            ptr,
            _marker: PhantomData,
        }
    }

    /// Access the cycle header
    pub fn header(&self) -> &CycleHeader {
        unsafe { &self.ptr.as_ref().header }
    }

    /// Check if two `IfaGc` point to the same allocation
    pub fn ptr_eq(this: &Self, other: &Self) -> bool {
        std::ptr::eq(this.ptr.as_ptr(), other.ptr.as_ptr())
    }

    /// Provides a mutable reference to the data, cloning it if shared.
    pub fn make_mut(this: &mut Self) -> &mut T
    where
        T: Clone,
    {
        if this.header().strong.get() != 1 {
            let cloned = (*this.borrow()).clone();
            *this = IfaGc::new(cloned);
        }
        assert_eq!(
            this.header().borrow_state.get(),
            0,
            "IfaGc::make_mut called while allocation is borrowed"
        );
        unsafe { &mut (*this.ptr.as_ptr()).data }
    }

    /// Try to borrow the inner value immutably without panicking on conflict.
    pub fn try_borrow(&self) -> Result<GcRef<'_, T>, GcBorrowError> {
        let state = &self.header().borrow_state;
        let cur = state.get();
        if cur < 0 {
            return Err(GcBorrowError::AlreadyMutablyBorrowed);
        }
        state.set(cur + 1);
        Ok(GcRef { gc: self })
    }

    /// Borrow the inner value immutably with runtime `RefCell`-style borrow tracking.
    pub fn borrow(&self) -> GcRef<'_, T> {
        self.try_borrow().expect("IfaGc already mutably borrowed")
    }

    /// Try to borrow the inner value mutably without panicking on conflict.
    pub fn try_borrow_mut(&self) -> Result<GcRefMut<'_, T>, GcBorrowError> {
        let state = &self.header().borrow_state;
        let cur = state.get();
        if cur != 0 {
            return Err(GcBorrowError::AlreadyBorrowed);
        }
        state.set(-1);
        Ok(GcRefMut { gc: self })
    }

    /// Borrow the inner value mutably with runtime `RefCell`-style borrow tracking.
    pub fn borrow_mut(&self) -> GcRefMut<'_, T> {
        self.try_borrow_mut().expect("IfaGc already borrowed")
    }
}

/// Error returned by [`IfaGc::try_borrow`] and [`IfaGc::try_borrow_mut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcBorrowError {
    AlreadyBorrowed,
    AlreadyMutablyBorrowed,
}

impl fmt::Display for GcBorrowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GcBorrowError::AlreadyBorrowed => write!(f, "IfaGc already borrowed"),
            GcBorrowError::AlreadyMutablyBorrowed => write!(f, "IfaGc already mutably borrowed"),
        }
    }
}

impl std::error::Error for GcBorrowError {}

/// Shared borrow guard for [`IfaGc<T>`].
pub struct GcRef<'a, T: Trace> {
    gc: &'a IfaGc<T>,
}

impl<T: Trace> Deref for GcRef<'_, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { &self.gc.ptr.as_ref().data }
    }
}

impl<T: Trace> Drop for GcRef<'_, T> {
    fn drop(&mut self) {
        let state = &self.gc.header().borrow_state;
        let cur = state.get();
        debug_assert!(cur > 0);
        state.set(cur - 1);
    }
}

/// Exclusive mutable borrow guard for [`IfaGc<T>`].
pub struct GcRefMut<'a, T: Trace> {
    gc: &'a IfaGc<T>,
}

impl<T: Trace> Deref for GcRefMut<'_, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { &self.gc.ptr.as_ref().data }
    }
}

impl<T: Trace> DerefMut for GcRefMut<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut (*self.gc.ptr.as_ptr()).data }
    }
}

impl<T: Trace> Drop for GcRefMut<'_, T> {
    fn drop(&mut self) {
        let state = &self.gc.header().borrow_state;
        debug_assert_eq!(state.get(), -1);
        state.set(0);
    }
}

impl<T: Trace> Clone for IfaGc<T> {
    fn clone(&self) -> Self {
        let header = self.header();
        header.strong.set(header.strong.get() + 1);
        header.color.set(Color::Black as u8); // BACON RAJAN CLONE RULE
        Self {
            ptr: self.ptr,
            _marker: PhantomData,
        }
    }
}

impl<T: Trace> Drop for IfaGc<T> {
    fn drop(&mut self) {
        let h = self.header();

        // If dismantling, do nothing to break the cycle recursively
        if Color::try_from(h.color.get()).unwrap_or(Color::Black) == Color::Red {
            return;
        }

        let rc = h.strong.get() - 1;
        h.strong.set(rc);

        if rc == 0 {
            // FIX: When strong hits 0, the node is unreachable regardless of
            // buffered state. Previously, if buffered==true, we skipped the free
            // and the collector would also skip it (strong==0 → not marked gray,
            // removed from roots, never collected). That was a memory leak on
            // every cloned IfaGc where both refs drop.
            h.color.set(Color::Black as u8);
            h.buffered.set(false);
            (h.drop_data_fn)(self.ptr.cast());
            (h.dealloc_fn)(self.ptr.cast());
        } else if is_gc_enabled()
            && Color::try_from(h.color.get()).unwrap_or(Color::Black) == Color::Black
        {
            h.color.set(Color::Purple as u8);
            if !h.buffered.get() {
                h.buffered.set(true);
                add_to_suspect_buffer(self.ptr.cast());
            }
        }
    }
}

impl<T: fmt::Debug + Trace> fmt::Debug for IfaGc<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.borrow(), f)
    }
}

impl<T: PartialEq + Trace> PartialEq for IfaGc<T> {
    fn eq(&self, other: &Self) -> bool {
        // Fast path: exact same pointer
        if std::ptr::eq(self.ptr.as_ptr(), other.ptr.as_ptr()) {
            return true;
        }
        // Fallback: value equality
        *self.borrow() == *other.borrow()
    }
}

impl<T: Eq + Trace> Eq for IfaGc<T> {}

impl<T: Trace> From<T> for IfaGc<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

// =========================================================================
// BACON-RAJAN CYCLE COLLECTOR IMPLEMENTATION
// =========================================================================

/// Free a collected node: drop its data then deallocate the node memory.
/// Separated from collect_cycles so we can release the SUSPECT_BUFFER RefMut first.
unsafe fn free_red_node(s: NonNull<CycleHeader>) {
    let h = unsafe { s.as_ref() };
    (h.drop_data_fn)(s);
    (h.dealloc_fn)(s);
}

pub fn collect_cycles() -> usize {
    if !is_gc_enabled() {
        return 0;
    }
    // FIX: Collect the list of reds first, then release the RefMut before
    // calling drop_data_fn. Previously, the RefMut was held across phases 4-5,
    // so any IfaGc::drop triggered by drop_data_fn would call
    // add_to_suspect_buffer → SUSPECT_BUFFER.borrow_mut() → panic.
    let reds: Vec<NonNull<CycleHeader>> = SUSPECT_BUFFER.with(|buf| {
        let mut roots = buf.borrow_mut();
        if roots.is_empty() {
            return Vec::new();
        }

        // 1. Mark Roots
        for i in 0..roots.len() {
            let s = roots[i];
            let h = unsafe { s.as_ref() };
            if Color::try_from(h.color.get()).unwrap_or(Color::Black) == Color::Purple
                && h.strong.get() > 0
            {
                mark_gray(s);
            } else {
                h.buffered.set(false);
            }
        }
        roots.retain(|s| unsafe { s.as_ref() }.buffered.get());

        // 2. Scan Roots
        for &s in roots.iter() {
            scan(s);
        }

        // 3. Collect White
        let mut reds = Vec::new();
        for &s in roots.iter() {
            let h = unsafe { s.as_ref() };
            h.buffered.set(false);
            collect_white(s, &mut reds);
        }

        roots.clear();

        reds
    });

    // 4 & 5. Free Red nodes — RefMut is released, so IfaGc::drop can safely
    // call add_to_suspect_buffer without panicking.
    let count = reds.len();
    for &s in &reds {
        unsafe {
            free_red_node(s);
        }
    }

    count
}

// =========================================================================
// ITERATIVE MARK/SCAN/COLLECT (no recursion → no stack overflow)
// =========================================================================

fn mark_gray(root: NonNull<CycleHeader>) {
    let mut stack: Vec<NonNull<CycleHeader>> = vec![root];

    while let Some(s) = stack.pop() {
        let h = unsafe { s.as_ref() };
        if Color::try_from(h.color.get()).unwrap_or(Color::Black) == Color::Gray {
            continue;
        }
        h.color.set(Color::Gray as u8);
        h.tracing_rc.set(h.strong.get());

        // Collect children, decrement their tracing_rc, push onto stack
        let mut children = Vec::new();
        (h.trace_fn)(s, &mut |child| {
            children.push(child);
        });
        for child in children {
            let ch = unsafe { child.as_ref() };
            ch.tracing_rc.set(ch.tracing_rc.get().saturating_sub(1));
            // Only push if not already gray (avoid redundant work)
            if Color::try_from(ch.color.get()).unwrap_or(Color::Black) != Color::Gray {
                stack.push(child);
            }
        }
    }
}

fn scan(root: NonNull<CycleHeader>) {
    let mut stack: Vec<NonNull<CycleHeader>> = vec![root];

    while let Some(s) = stack.pop() {
        let h = unsafe { s.as_ref() };
        if Color::try_from(h.color.get()).unwrap_or(Color::Black) != Color::Gray {
            continue;
        }
        if h.tracing_rc.get() > 0 {
            scan_black(s);
        } else {
            h.color.set(Color::White as u8);
            let mut children = Vec::new();
            (h.trace_fn)(s, &mut |child| {
                children.push(child);
            });
            for child in children {
                stack.push(child);
            }
        }
    }
}

fn scan_black(s: NonNull<CycleHeader>) {
    let mut stack: Vec<NonNull<CycleHeader>> = vec![s];

    while let Some(s) = stack.pop() {
        let h = unsafe { s.as_ref() };
        h.color.set(Color::Black as u8);
        let mut children = Vec::new();
        (h.trace_fn)(s, &mut |child| {
            children.push(child);
        });
        for child in children {
            let ch = unsafe { child.as_ref() };
            if Color::try_from(ch.color.get()).unwrap_or(Color::Black) != Color::Black {
                stack.push(child);
            }
        }
    }
}

fn collect_white(s: NonNull<CycleHeader>, reds: &mut Vec<NonNull<CycleHeader>>) {
    let mut stack: Vec<NonNull<CycleHeader>> = vec![s];

    while let Some(s) = stack.pop() {
        let h = unsafe { s.as_ref() };
        if Color::try_from(h.color.get()).unwrap_or(Color::Black) == Color::White
            && !h.buffered.get()
        {
            h.color.set(Color::Red as u8);
            reds.push(s);
            let mut children = Vec::new();
            (h.trace_fn)(s, &mut |child| {
                children.push(child);
            });
            for child in children {
                stack.push(child);
            }
        }
    }
}
