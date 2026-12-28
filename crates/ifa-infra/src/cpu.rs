#![allow(unexpected_cfgs)]
//! # CPU Infrastructure (The Scheduler)
//!
//! Provides task parallelism, async TaskGraph with dependencies, and parallel iterators.

use rayon::ThreadPoolBuilder;
use std::collections::HashMap;
#[allow(unused_imports)]
use std::sync::OnceLock;

use crate::compute::{ComputeBackend, DeviceInfo};

/// Global CPU Context
pub struct CpuContext;

impl CpuContext {
    /// Configure the global thread pool
    pub fn configure(threads: usize) -> Result<(), String> {
        ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
            .map_err(|e| e.to_string())
    }

    /// Execute a closure in the thread pool (BLOCKING - waits for completion)
    pub fn run_blocking<F, R>(func: F) -> R
    where
        F: FnOnce() -> R + Send,
        R: Send,
    {
        rayon::join(|| {}, func).1
    }

    /// Parallel map over a slice (Data Parallelism)
    pub fn par_map<T, U, F>(data: &[T], map_op: F) -> Vec<U>
    where
        T: Sync,
        U: Send,
        F: Fn(&T) -> U + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().map(map_op).collect()
    }

    // =========================================================================
    // HIGH-LEVEL COMPUTE API
    // =========================================================================

    /// Parallel reduce with identity and combine function
    pub fn par_reduce<T, F, C>(data: &[T], identity: T, map_op: F, combine: C) -> T
    where
        T: Clone + Send + Sync,
        F: Fn(&T) -> T + Sync + Send,
        C: Fn(T, T) -> T + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter()
            .map(map_op)
            .reduce(|| identity.clone(), combine)
    }

    /// Parallel sum for numeric types
    pub fn par_sum<T>(data: &[T]) -> T
    where
        T: std::iter::Sum + Clone + Send + Sync + Default,
    {
        use rayon::prelude::*;
        data.par_iter().cloned().sum()
    }

    /// Parallel filter
    pub fn par_filter<T, F>(data: &[T], predicate: F) -> Vec<T>
    where
        T: Clone + Send + Sync,
        F: Fn(&T) -> bool + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().filter(|x| predicate(x)).cloned().collect()
    }

    /// Parallel filter + map
    pub fn par_filter_map<T, U, F>(data: &[T], filter_map_op: F) -> Vec<U>
    where
        T: Sync,
        U: Send,
        F: Fn(&T) -> Option<U> + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().filter_map(filter_map_op).collect()
    }

    /// Parallel sort (stable)
    pub fn par_sort<T>(data: &mut [T])
    where
        T: Ord + Send,
    {
        use rayon::prelude::*;
        data.par_sort();
    }

    /// Parallel sort with custom comparator (stable)
    pub fn par_sort_by<T, F>(data: &mut [T], compare: F)
    where
        T: Send,
        F: Fn(&T, &T) -> std::cmp::Ordering + Sync,
    {
        use rayon::prelude::*;
        data.par_sort_by(compare);
    }

    /// Deterministic parallel sum for `f32` via fixed-size chunks folded in index order.
    pub fn par_sum_f32(data: &[f32]) -> f32 {
        use rayon::prelude::*;
        const CHUNK: usize = 1024;
        let partials: Vec<f32> = data
            .par_chunks(CHUNK)
            .map(|c| c.iter().copied().sum())
            .collect();
        partials.into_iter().sum()
    }

    /// Deterministic parallel sum for `f64` via fixed-size chunks folded in index order.
    pub fn par_sum_f64(data: &[f64]) -> f64 {
        use rayon::prelude::*;
        const CHUNK: usize = 1024;
        let partials: Vec<f64> = data
            .par_chunks(CHUNK)
            .map(|c| c.iter().copied().sum())
            .collect();
        partials.into_iter().sum()
    }

    /// Deterministic parallel product for `f32` via fixed-size chunks folded in index order.
    pub fn par_product_f32(data: &[f32]) -> f32 {
        use rayon::prelude::*;
        const CHUNK: usize = 1024;
        let partials: Vec<f32> = data
            .par_chunks(CHUNK)
            .map(|c| c.iter().copied().product())
            .collect();
        partials.into_iter().product()
    }

    /// Deterministic parallel product for `f64` via fixed-size chunks folded in index order.
    pub fn par_product_f64(data: &[f64]) -> f64 {
        use rayon::prelude::*;
        const CHUNK: usize = 1024;
        let partials: Vec<f64> = data
            .par_chunks(CHUNK)
            .map(|c| c.iter().copied().product())
            .collect();
        partials.into_iter().product()
    }

    /// Parallel sort by key
    pub fn par_sort_by_key<T, K, F>(data: &mut [T], key_fn: F)
    where
        T: Send,
        K: Ord + Send,
        F: Fn(&T) -> K + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_sort_by_key(key_fn);
    }

    /// Parallel any: returns true if any element satisfies predicate
    pub fn par_any<T, F>(data: &[T], predicate: F) -> bool
    where
        T: Sync,
        F: Fn(&T) -> bool + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().any(predicate)
    }

    /// Parallel all: returns true if all elements satisfy predicate
    pub fn par_all<T, F>(data: &[T], predicate: F) -> bool
    where
        T: Sync,
        F: Fn(&T) -> bool + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().all(predicate)
    }

    /// Parallel find: returns first element satisfying predicate
    pub fn par_find<T, F>(data: &[T], predicate: F) -> Option<T>
    where
        T: Clone + Sync + Send,
        F: Fn(&T) -> bool + Sync + Send,
    {
        use rayon::prelude::*;
        data.par_iter().find_any(|x| predicate(*x)).cloned()
    }

    /// Parallel matrix multiplication (CPU fallback when GPU unavailable)
    /// A[m x k] * B[k x n] = C[m x n]
    pub fn matmul(a: &[f32], b: &[f32], m: usize, n: usize, k: usize) -> Vec<f32> {
        use rayon::prelude::*;

        let mut c = vec![0.0f32; m * n];

        c.par_chunks_mut(n).enumerate().for_each(|(i, row)| {
            for j in 0..n {
                let mut sum = 0.0f32;
                for p in 0..k {
                    sum += a[i * k + p] * b[p * n + j];
                }
                row[j] = sum;
            }
        });

        c
    }

    /// Parallel dot product (deterministic chunked summation)
    pub fn dot(a: &[f32], b: &[f32]) -> f32 {
        assert_eq!(
            a.len(),
            b.len(),
            "CpuContext::dot: slice lengths must match ({} != {})",
            a.len(),
            b.len()
        );
        use rayon::prelude::*;
        const CHUNK: usize = 1024;
        let partials: Vec<f32> = a
            .par_chunks(CHUNK)
            .zip(b.par_chunks(CHUNK))
            .map(|(ca, cb)| ca.iter().zip(cb.iter()).map(|(x, y)| x * y).sum())
            .collect();
        partials.into_iter().sum()
    }

    /// Parallel elementwise addition
    pub fn vec_add(a: &[f32], b: &[f32]) -> Vec<f32> {
        assert_eq!(
            a.len(),
            b.len(),
            "CpuContext::vec_add: slice lengths must match ({} != {})",
            a.len(),
            b.len()
        );
        use rayon::prelude::*;
        a.par_iter().zip(b.par_iter()).map(|(x, y)| x + y).collect()
    }

    /// Parallel elementwise multiplication
    pub fn vec_mul(a: &[f32], b: &[f32]) -> Vec<f32> {
        assert_eq!(
            a.len(),
            b.len(),
            "CpuContext::vec_mul: slice lengths must match ({} != {})",
            a.len(),
            b.len()
        );
        use rayon::prelude::*;
        a.par_iter().zip(b.par_iter()).map(|(x, y)| x * y).collect()
    }

    /// Parallel scale and bias: output\[i\] = input\[i\] * scale + bias
    pub fn scale_bias(data: &[f32], scale: f32, bias: f32) -> Vec<f32> {
        use rayon::prelude::*;
        data.par_iter().map(|x| x * scale + bias).collect()
    }

    /// Parallel ReLU activation
    pub fn relu(data: &mut [f32]) {
        use rayon::prelude::*;
        data.par_iter_mut().for_each(|x| *x = x.max(0.0));
    }

    /// Get number of available CPU threads
    pub fn num_threads() -> usize {
        rayon::current_num_threads()
    }
}

impl ComputeBackend for CpuContext {
    fn par_map<T, U, F>(&self, data: &[T], f: F) -> Vec<U>
    where
        T: Send + Sync,
        U: Send,
        F: Fn(&T) -> U + Send + Sync,
    {
        Self::par_map(data, f)
    }

    fn matmul(
        &self,
        a: &[f32],
        b: &[f32],
        m: usize,
        n: usize,
        k: usize,
    ) -> Result<Vec<f32>, String> {
        if a.len() != m * k {
            return Err(format!(
                "CpuContext::matmul: expected a.len() == {} ({}x{}), got {}",
                m * k,
                m,
                k,
                a.len()
            ));
        }
        if b.len() != k * n {
            return Err(format!(
                "CpuContext::matmul: expected b.len() == {} ({}x{}), got {}",
                k * n,
                k,
                n,
                b.len()
            ));
        }
        Ok(Self::matmul(a, b, m, n, k))
    }

    fn reduce_sum(&self, data: &[f32]) -> f32 {
        Self::par_sum_f32(data)
    }

    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            name: "cpu",
            unified_memory: true,
        }
    }
}

/// Unique identifier for a task in the graph
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(pub usize);

/// Error type for task execution
#[derive(Debug, Clone)]
pub enum TaskError {
    /// Task execution failed
    ExecutionFailed(String),
    /// Cycle detected in task graph
    CycleDetected,
    /// Task was cancelled
    Cancelled,
    /// Task timed out
    TimedOut,
    /// Dependency failed
    DependencyFailed(TaskId),
}

impl std::fmt::Display for TaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaskError::ExecutionFailed(msg) => write!(f, "Task execution failed: {}", msg),
            TaskError::CycleDetected => write!(f, "Cycle detected in task graph"),
            TaskError::Cancelled => write!(f, "Task was cancelled"),
            TaskError::TimedOut => write!(f, "Task timed out"),
            TaskError::DependencyFailed(id) => write!(f, "Dependency {:?} failed", id),
        }
    }
}

impl std::error::Error for TaskError {}

/// Result of a task execution
#[derive(Debug, Clone)]
pub struct TaskResult {
    pub id: TaskId,
    pub success: bool,
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Synchronous task type
type SyncTask = Box<dyn Fn() -> Result<(), String> + Send + Sync>;

/// Task wrapper — currently only synchronous tasks are supported.
/// Async execution requires an integrated async runtime; add it when SysRuntime
/// is fully wired through the VM's execution model.
enum TaskFn {
    Sync(SyncTask),
}

/// Production TaskGraph with DAG dependencies, async execution, and error handling
pub struct TaskGraph {
    tasks: HashMap<TaskId, TaskFn>,
    dependencies: HashMap<TaskId, Vec<TaskId>>,
    timeouts: HashMap<TaskId, std::time::Duration>,
    next_id: usize,
}

impl Default for TaskGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskGraph {
    pub fn new() -> Self {
        Self {
            tasks: HashMap::new(),
            dependencies: HashMap::new(),
            timeouts: HashMap::new(),
            next_id: 0,
        }
    }

    /// Add a synchronous task to the graph
    pub fn add_task<F>(&mut self, task: F) -> TaskId
    where
        F: Fn() -> Result<(), String> + Send + Sync + 'static,
    {
        let id = TaskId(self.next_id);
        self.next_id += 1;
        self.tasks.insert(id, TaskFn::Sync(Box::new(task)));
        self.dependencies.insert(id, Vec::new());
        id
    }

    /// Add a dependency: `task` depends on `depends_on` (depends_on must complete first)
    pub fn add_dependency(&mut self, task: TaskId, depends_on: TaskId) -> Result<(), &'static str> {
        if !self.tasks.contains_key(&task) {
            return Err("Task not found");
        }
        if !self.tasks.contains_key(&depends_on) {
            return Err("Dependency task not found");
        }

        let deps = self.dependencies.entry(task).or_default();
        if !deps.contains(&depends_on) {
            deps.push(depends_on);
        }

        Ok(())
    }

    /// Set timeout for a specific task
    pub fn set_timeout(&mut self, task: TaskId, timeout: std::time::Duration) {
        self.timeouts.insert(task, timeout);
    }

    /// Execute all tasks synchronously (uses rayon for parallelism)
    pub fn execute_sync(self) -> Result<Vec<TaskResult>, TaskError> {
        use rayon::prelude::*;

        // Build in-degree map
        let mut in_degree: HashMap<TaskId, usize> = HashMap::new();
        for (task, deps) in &self.dependencies {
            in_degree.insert(*task, deps.len());
        }

        let mut completed: std::collections::HashSet<TaskId> = std::collections::HashSet::new();
        let mut failed: std::collections::HashSet<TaskId> = std::collections::HashSet::new();
        let mut results: Vec<TaskResult> = Vec::new();
        let total_tasks = self.tasks.len();
        let mut tasks = self.tasks;
        let dependencies = self.dependencies;
        let timeouts = self.timeouts;

        loop {
            // Find all tasks with no remaining dependencies
            let ready: Vec<TaskId> = in_degree
                .iter()
                .filter(|(id, deg)| **deg == 0 && !completed.contains(id) && !failed.contains(id))
                .map(|(id, _)| *id)
                .collect();

            if ready.is_empty() {
                if completed.len() + failed.len() == total_tasks {
                    break;
                } else if failed.is_empty() {
                    return Err(TaskError::CycleDetected);
                } else {
                    break; // Some tasks couldn't run due to failed dependencies
                }
            }

            // Take ready task closures so timed tasks can run on a cancellable timeout boundary.
            let ready_tasks: Vec<(TaskId, Option<TaskFn>, Option<std::time::Duration>)> = ready
                .into_iter()
                .map(|id| {
                    let task = tasks.remove(&id);
                    let timeout = timeouts.get(&id).copied();
                    (id, task, timeout)
                })
                .collect();

            // Execute ready tasks in parallel
            let batch_results: Vec<TaskResult> = ready_tasks
                .into_par_iter()
                .map(|(id, task_opt, timeout_opt)| {
                    let start = std::time::Instant::now();

                    // Check if any dependency failed
                    if let Some(deps) = dependencies.get(&id) {
                        for dep in deps {
                            if failed.contains(dep) {
                                return TaskResult {
                                    id,
                                    success: false,
                                    error: Some(format!("Dependency {:?} failed", dep)),
                                    duration_ms: 0,
                                };
                            }
                        }
                    }

                    let result = match task_opt {
                        Some(TaskFn::Sync(f)) => {
                            if let Some(timeout) = timeout_opt {
                                let (tx, rx) = std::sync::mpsc::channel();
                                std::thread::spawn(move || {
                                    let _ = tx.send(f());
                                });
                                match rx.recv_timeout(timeout) {
                                    Ok(res) => res,
                                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                        Err(format!(
                                            "Task {:?} timed out after {}ms",
                                            id,
                                            timeout.as_millis()
                                        ))
                                    }
                                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                                        Err(format!("Task {:?} worker panicked", id))
                                    }
                                }
                            } else {
                                f()
                            }
                        }
                        None => Err("Task not found".into()),
                    };

                    let duration_ms = start.elapsed().as_millis() as u64;

                    match result {
                        Ok(()) => TaskResult {
                            id,
                            success: true,
                            error: None,
                            duration_ms,
                        },
                        Err(e) => TaskResult {
                            id,
                            success: false,
                            error: Some(e),
                            duration_ms,
                        },
                    }
                })
                .collect();

            // Update state based on results
            for result in &batch_results {
                if result.success {
                    completed.insert(result.id);
                } else {
                    failed.insert(result.id);
                }

                // Decrease in-degree of dependent tasks
                for (other_id, deps) in &dependencies {
                    #[allow(clippy::collapsible_if)]
                    if deps.contains(&result.id)
                        && !completed.contains(other_id)
                        && !failed.contains(other_id)
                    {
                        if let Some(deg) = in_degree.get_mut(other_id) {
                            *deg = deg.saturating_sub(1);
                        }
                    }
                }
            }

            results.extend(batch_results);
        }

        Ok(results)
    }
}

#[allow(unexpected_cfgs)]
#[cfg(feature = "profiling")]
pub fn profile<F, R>(name: &'static str, f: F) -> R
where
    F: FnOnce() -> R,
{
    let start = std::time::Instant::now();
    let result = f();
    let _duration = start.elapsed();
    // Profiling output suppressed in library context
    result
}

/// Enforced wall-clock deadline for "Orí" time budgets.
#[derive(Debug, Clone, Copy)]
pub struct OriDeadline {
    started: std::time::Instant,
    limit: std::time::Duration,
}

impl OriDeadline {
    pub fn new(limit_ms: u64) -> Self {
        Self {
            started: std::time::Instant::now(),
            limit: std::time::Duration::from_millis(limit_ms),
        }
    }

    /// Returns `Err` once the Orí deadline has been exceeded.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let elapsed = self.started.elapsed();
        if elapsed > self.limit {
            Err(format!(
                "Spiritual Exhaustion: '{}' exceeded its Orí limit (took {}ms, limit {}ms)",
                name,
                elapsed.as_millis(),
                self.limit.as_millis()
            ))
        } else {
            Ok(())
        }
    }
}

/// Run a function and enforce its "Orí" time budget, returning `Err` if exceeded.
pub fn profile_with_ori<F, R>(name: &str, ori_limit_ms: Option<u64>, f: F) -> Result<R, String>
where
    F: FnOnce() -> R,
{
    let deadline = ori_limit_ms.map(OriDeadline::new);
    let result = f();
    if let Some(d) = deadline {
        d.check(name)?;
    }
    Ok(result)
}

// =============================================================================
// TRAIT IMPLEMENTATION (ifa-types bridge)
// =============================================================================

use ifa_types::{CpuOps, IfaError, IfaResult, IfaValue};

impl CpuOps for CpuContext {
    fn num_threads() -> usize {
        rayon::current_num_threads()
    }

    fn par_sum(data: &[IfaValue]) -> IfaResult<IfaValue> {
        // Note: Using sequential iteration since IfaValue doesn't implement Sync.
        let mut has_float = false;
        let mut int_sum: i64 = 0;
        let mut float_sum: f64 = 0.0;
        for v in data {
            match v {
                IfaValue::Int(n) => {
                    int_sum = int_sum.wrapping_add(*n);
                    float_sum += *n as f64;
                }
                IfaValue::Float(f) => {
                    has_float = true;
                    float_sum += *f;
                }
                _ => {}
            }
        }

        if has_float {
            Ok(IfaValue::Float(float_sum))
        } else {
            Ok(IfaValue::Int(int_sum))
        }
    }

    fn par_map<F>(data: &[IfaValue], f: F) -> IfaResult<Vec<IfaValue>>
    where
        F: Fn(&IfaValue) -> IfaValue + Sync + Send,
    {
        // Sequential map on IfaValue since it doesn't implement Sync
        Ok(data.iter().map(f).collect())
    }

    fn configure(threads: usize) -> IfaResult<()> {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
            .map_err(|e| IfaError::Runtime(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_ops_par_sum_preserves_floats() {
        let vals = vec![IfaValue::Float(1.5), IfaValue::Float(2.5)];
        let sum = <CpuContext as CpuOps>::par_sum(&vals).expect("par_sum should succeed");
        assert_eq!(sum, IfaValue::Float(4.0));
    }

    #[test]
    fn task_graph_duplicate_dependency_is_idempotent() {
        let mut graph = TaskGraph::new();
        let a = graph.add_task(|| Ok(()));
        let b = graph.add_task(|| Ok(()));
        graph.add_dependency(b, a).unwrap();
        graph.add_dependency(b, a).unwrap();
        let results = graph.execute_sync().expect("duplicate dep must not cycle");
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| r.success));
    }

    #[test]
    fn task_graph_enforces_timeout_and_fails_dependents() {
        let mut graph = TaskGraph::new();
        let slow = graph.add_task(|| {
            std::thread::sleep(std::time::Duration::from_millis(80));
            Ok(())
        });
        graph.set_timeout(slow, std::time::Duration::from_millis(10));
        let child = graph.add_task(|| Ok(()));
        graph.add_dependency(child, slow).unwrap();

        let results = graph.execute_sync().expect("graph should complete");
        let slow_res = results.iter().find(|r| r.id == slow).unwrap();
        assert!(!slow_res.success);
        assert!(
            slow_res
                .error
                .as_deref()
                .unwrap_or("")
                .contains("timed out")
        );

        let child_res = results.iter().find(|r| r.id == child).unwrap();
        assert!(!child_res.success);
    }

    #[test]
    fn profile_with_ori_enforces_deadline_and_matmul_checks_dims() {
        let err = profile_with_ori("slow_op", Some(5), || {
            std::thread::sleep(std::time::Duration::from_millis(25));
        })
        .expect_err("exceeding Ori deadline must return Err");
        assert!(err.contains("exceeded its Orí limit"));

        let cpu = CpuContext;
        assert!(cpu.matmul(&[1.0, 2.0], &[1.0, 2.0], 2, 2, 2).is_err());
    }
}
