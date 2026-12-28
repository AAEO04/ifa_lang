//! CPU Domain (Domain 18) wrapper
//! Implements Zero-Copy CpuOponView memory abstraction.

use ifa_infra::cpu::CpuContext;
use ifa_types::value_union::IfaValue;
use ifa_types::{IfaError, IfaResult};
use std::sync::{Arc, RwLock};

/// A hardware-aware zero-copy buffer for CPU computing.
/// Registered in the VM's ResourceRegistry as `IfaValue::Resource(token)`.
pub struct CpuOponView {
    pub buffer: RwLock<Vec<f32>>,
}

pub fn dispatch(
    method: &str,
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    match method {
        "configure" | "to" => handle_configure(args),
        "positive" | "rere" => handle_iterator_method("positive", args, ctx),
        "negative" | "odi" => handle_iterator_method("negative", args, ctx),
        "nonzero" | "kiiodo" => handle_iterator_method("nonzero", args, ctx),
        "even" | "dogba" => handle_iterator_method("even", args, ctx),
        "odd" | "aidogba" => handle_iterator_method("odd", args, ctx),
        "sum" | "apapo" => handle_iterator_method("sum", args, ctx),
        "product" | "prod" => handle_iterator_method("product", args, ctx),
        "min" | "kere" => handle_iterator_method("min", args, ctx),
        "max" | "tobi" => handle_iterator_method("max", args, ctx),
        "par_sum" | "apapojo" => handle_iterator_method("par_sum", args, ctx),
        "par_filter" | "filter" => handle_iterator_method("par_filter", args, ctx),
        "par_sort" | "sort" => handle_iterator_method("par_sort", args, ctx),

        "threads" | "num_threads" => Ok(IfaValue::Int(CpuContext::num_threads() as i64)),
        "alloc_buffer" | "pinapo" => handle_alloc_buffer(args, ctx),
        "read_buffer" | "kaapo" => handle_read_buffer(args, ctx),
        "write_buffer" | "koapo" => handle_write_buffer(args, ctx),
        "par_map" | "map" => handle_par_map(args, ctx),
        "par_reduce" | "reduce" => handle_par_reduce(args, ctx),
        _ => Err(IfaError::Custom(format!(
            "Cpu: unknown method '{}'",
            method
        ))),
    }
}

fn handle_configure(args: Vec<IfaValue>) -> IfaResult<IfaValue> {
    let threads = match args.first() {
        Some(IfaValue::Int(i)) if *i > 0 => *i as usize,
        Some(IfaValue::Float(f)) if *f > 0.0 => *f as usize,
        Some(other) => {
            return Err(IfaError::TypeError {
                expected: "positive Int or Float".into(),
                got: other.type_name().into(),
            });
        }
        None => {
            return Err(IfaError::ArgumentError(
                "Cpu.configure expects a thread count".into(),
            ));
        }
    };
    CpuContext::configure(threads).map_err(IfaError::Runtime)?;
    Ok(IfaValue::null())
}

fn handle_alloc_buffer(
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    let size = match args.first() {
        Some(IfaValue::Int(i)) if *i > 0 => *i as usize,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.alloc_buffer: arg must be size (int)".into(),
            ));
        }
    };

    let view = CpuOponView {
        buffer: RwLock::new(vec![0.0; size]),
    };

    let token = ctx.resource_registry().register(view);
    Ok(IfaValue::Resource(Arc::new(token)))
}

fn handle_read_buffer(
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    let view_token = match args.first() {
        Some(IfaValue::Resource(r)) => **r,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.read_buffer: first arg must be CpuOponView".into(),
            ));
        }
    };

    let registry = ctx.resource_registry();
    let view = registry
        .get::<CpuOponView>(view_token)
        .ok_or_else(|| IfaError::Runtime("CpuOponView handle not found".into()))?;

    let buffer = view
        .buffer
        .read()
        .map_err(|_| IfaError::Runtime("CpuOponView read lock poisoned".into()))?;
    ctx.consume_sub_tick_fuel(buffer.len() as u64, 64)?;
    let mut list = Vec::with_capacity(buffer.len());
    for &val in buffer.iter() {
        list.push(IfaValue::Float(val as f64));
    }

    Ok(IfaValue::List(ifa_types::gc::IfaGc::new(list)))
}

fn handle_write_buffer(
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    let view_token = match args.first() {
        Some(IfaValue::Resource(r)) => **r,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.write_buffer: first arg must be CpuOponView".into(),
            ));
        }
    };
    let list_val = match args.get(1) {
        Some(IfaValue::List(l)) => l,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.write_buffer: second arg must be a List of numbers".into(),
            ));
        }
    };

    let registry = ctx.resource_registry();
    let view = registry
        .get::<CpuOponView>(view_token)
        .ok_or_else(|| IfaError::Runtime("CpuOponView handle not found".into()))?;

    // Take the write lock first: validates size and writes in one atomic hold,
    // closing the TOCTOU window that existed when a read lock was taken for
    // validation and then dropped before re-acquiring the write lock.
    let mut buffer = view
        .buffer
        .write()
        .map_err(|_| IfaError::Runtime("CpuOponView write lock poisoned".into()))?;
    let list_borrow = list_val.borrow();
    if list_borrow.len() != buffer.len() {
        return Err(IfaError::Runtime(format!(
            "List size {} does not match CpuOponView size {}",
            list_borrow.len(),
            buffer.len()
        )));
    }
    ctx.consume_sub_tick_fuel(buffer.len() as u64, 64)?;
    for (i, item) in list_borrow.iter().enumerate() {
        match item {
            IfaValue::Float(f) => buffer[i] = *f as f32,
            IfaValue::Int(n) => buffer[i] = *n as f32,
            _ => return Err(IfaError::Runtime("List must contain only numbers".into())),
        }
    }

    Ok(IfaValue::null())
}

fn handle_par_map(args: Vec<IfaValue>, ctx: &mut ifa_vm::native::VmContext) -> IfaResult<IfaValue> {
    let view_token = match args.first() {
        Some(IfaValue::Resource(r)) => **r,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.par_map: first arg must be CpuOponView".into(),
            ));
        }
    };
    let op = match args.get(1) {
        Some(IfaValue::Str(s)) => s.to_string(),
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.par_map: second arg must be operation string".into(),
            ));
        }
    };

    let registry = ctx.resource_registry();
    let view = registry
        .get::<CpuOponView>(view_token)
        .ok_or_else(|| IfaError::Runtime("CpuOponView handle not found".into()))?;

    // Pre-validate operation so we don't panic inside Rayon loop
    map_numeric_op(0.0, &op)?;

    let buffer = view
        .buffer
        .read()
        .map_err(|_| IfaError::Runtime("CpuOponView read lock poisoned".into()))?;
    ctx.consume_sub_tick_fuel(buffer.len() as u64, 64)?;
    let mapped = CpuContext::par_map(&buffer, |x| map_numeric_op(*x, &op).unwrap_or(0.0));

    let new_view = CpuOponView {
        buffer: RwLock::new(mapped),
    };

    let token = registry.register(new_view);
    Ok(IfaValue::Resource(Arc::new(token)))
}

fn handle_par_reduce(
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    let view_token = match args.first() {
        Some(IfaValue::Resource(r)) => **r,
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.par_reduce: first arg must be CpuOponView".into(),
            ));
        }
    };
    let op = match args.get(1) {
        Some(IfaValue::Str(s)) => s.to_string(),
        _ => {
            return Err(IfaError::ArgumentError(
                "cpu.par_reduce: second arg must be operation string".into(),
            ));
        }
    };

    let registry = ctx.resource_registry();
    let view = registry
        .get::<CpuOponView>(view_token)
        .ok_or_else(|| IfaError::Runtime("CpuOponView handle not found".into()))?;

    // Pre-validate
    reduce_numeric_op(&[0.0], &op)?;

    let buffer = view
        .buffer
        .read()
        .map_err(|_| IfaError::Runtime("CpuOponView read lock poisoned".into()))?;
    ctx.consume_sub_tick_fuel(buffer.len() as u64, 64)?;
    let result = reduce_numeric_op(&buffer, &op)?;

    Ok(IfaValue::Float(result as f64))
}

fn map_numeric_op(value: f32, op: &str) -> IfaResult<f32> {
    match op {
        "square" => Ok(value * value),
        "cube" => Ok(value * value * value),
        "double" => Ok(value * 2.0),
        "increment" | "inc" => Ok(value + 1.0),
        "decrement" | "dec" => Ok(value - 1.0),
        "neg" | "negate" => Ok(-value),
        "abs" => Ok(value.abs()),
        "sqrt" => Ok(value.sqrt()),
        _ => Err(IfaError::ArgumentError(format!(
            "Cpu.par_map unknown operation '{}'",
            op
        ))),
    }
}

fn reduce_numeric_op(data: &[f32], op: &str) -> IfaResult<f32> {
    match op {
        "sum" => Ok(CpuContext::par_sum_f32(data)),
        "product" | "prod" => Ok(CpuContext::par_product_f32(data)),
        "min" => Ok(CpuContext::par_reduce(
            data,
            f32::INFINITY,
            |x| *x,
            |a: f32, b: f32| a.min(b),
        )),
        "max" => Ok(CpuContext::par_reduce(
            data,
            f32::NEG_INFINITY,
            |x| *x,
            |a: f32, b: f32| a.max(b),
        )),
        _ => Err(IfaError::ArgumentError(format!(
            "Cpu.par_reduce unknown operation '{}'",
            op
        ))),
    }
}

fn handle_iterator_method(
    method: &str,
    args: Vec<IfaValue>,
    ctx: &mut ifa_vm::native::VmContext,
) -> IfaResult<IfaValue> {
    if args.is_empty() {
        return Err(IfaError::ArgumentError(format!(
            "Cpu.{} expects at least 1 argument",
            method
        )));
    }
    let list_val = &args[0];

    // Convert IfaValue to a vector of f64 for math operations if possible
    let mut vec_f64 = Vec::new();
    let mut vec_int = Vec::new();
    let mut is_float = false;

    if let IfaValue::List(list) = list_val {
        for v in list.borrow().iter() {
            match v {
                IfaValue::Float(f) => {
                    is_float = true;
                    vec_f64.push(*f);
                    vec_int.push(*f as i64);
                }
                IfaValue::Int(i) => {
                    vec_f64.push(*i as f64);
                    vec_int.push(*i);
                }
                _ => {
                    return Err(IfaError::TypeError {
                        expected: "List of numbers".into(),
                        got: v.type_name().into(),
                    });
                }
            }
        }
    } else {
        return Err(IfaError::TypeError {
            expected: "List".into(),
            got: list_val.type_name().into(),
        });
    }

    let len = if is_float {
        vec_f64.len()
    } else {
        vec_int.len()
    };
    ctx.consume_sub_tick_fuel(len as u64, 64)?;

    match method {
        "positive" => {
            let res: Vec<IfaValue> = if is_float {
                CpuContext::par_filter(&vec_f64, |&x| x > 0.0)
                    .into_iter()
                    .map(IfaValue::float)
                    .collect()
            } else {
                CpuContext::par_filter(&vec_int, |&x| x > 0)
                    .into_iter()
                    .map(IfaValue::int)
                    .collect()
            };
            Ok(IfaValue::list(res))
        }
        "negative" => {
            let res: Vec<IfaValue> = if is_float {
                CpuContext::par_filter(&vec_f64, |&x| x < 0.0)
                    .into_iter()
                    .map(IfaValue::float)
                    .collect()
            } else {
                CpuContext::par_filter(&vec_int, |&x| x < 0)
                    .into_iter()
                    .map(IfaValue::int)
                    .collect()
            };
            Ok(IfaValue::list(res))
        }
        "nonzero" => {
            let res: Vec<IfaValue> = if is_float {
                CpuContext::par_filter(&vec_f64, |&x| x != 0.0)
                    .into_iter()
                    .map(IfaValue::float)
                    .collect()
            } else {
                CpuContext::par_filter(&vec_int, |&x| x != 0)
                    .into_iter()
                    .map(IfaValue::int)
                    .collect()
            };
            Ok(IfaValue::list(res))
        }
        "even" => {
            let res: Vec<IfaValue> = CpuContext::par_filter(&vec_int, |&x| x % 2 == 0)
                .into_iter()
                .map(IfaValue::int)
                .collect();
            Ok(IfaValue::list(res))
        }
        "odd" => {
            let res: Vec<IfaValue> = CpuContext::par_filter(&vec_int, |&x| x % 2 != 0)
                .into_iter()
                .map(IfaValue::int)
                .collect();
            Ok(IfaValue::list(res))
        }
        "sum" | "par_sum" => {
            if is_float {
                let sum = CpuContext::par_sum_f64(&vec_f64);
                Ok(IfaValue::float(sum))
            } else {
                let sum = CpuContext::par_sum(&vec_int);
                Ok(IfaValue::int(sum))
            }
        }
        "product" => {
            if is_float {
                let prod = CpuContext::par_product_f64(&vec_f64);
                Ok(IfaValue::float(prod))
            } else {
                let prod = CpuContext::par_reduce(&vec_int, 1i64, |x| *x, |a, b| a.wrapping_mul(b));
                Ok(IfaValue::int(prod))
            }
        }
        "min" => {
            if is_float {
                let m = CpuContext::par_reduce(&vec_f64, f64::INFINITY, |x| *x, |a, b| a.min(b));
                Ok(IfaValue::float(m))
            } else {
                let m = if vec_int.is_empty() {
                    0
                } else {
                    CpuContext::par_reduce(&vec_int, i64::MAX, |x| *x, |a, b| a.min(b))
                };
                Ok(IfaValue::int(m))
            }
        }
        "max" => {
            if is_float {
                let m =
                    CpuContext::par_reduce(&vec_f64, f64::NEG_INFINITY, |x| *x, |a, b| a.max(b));
                Ok(IfaValue::float(m))
            } else {
                let m = if vec_int.is_empty() {
                    0
                } else {
                    CpuContext::par_reduce(&vec_int, i64::MIN, |x| *x, |a, b| a.max(b))
                };
                Ok(IfaValue::int(m))
            }
        }
        "par_sort" => {
            if is_float {
                CpuContext::par_sort_by(&mut vec_f64, |a, b| {
                    a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                });
                Ok(IfaValue::list(
                    vec_f64.into_iter().map(IfaValue::float).collect(),
                ))
            } else {
                CpuContext::par_sort(&mut vec_int);
                Ok(IfaValue::list(
                    vec_int.into_iter().map(IfaValue::int).collect(),
                ))
            }
        }
        "par_filter" => {
            // par_filter requires a closure argument that the VM dispatch layer cannot
            // currently pass through. Returning identity silently would give wrong results.
            Err(IfaError::Custom(
                "Cpu.par_filter requires a closure — not yet callable via VM dispatch".into(),
            ))
        }
        _ => Err(IfaError::ArgumentError(format!(
            "Unknown Cpu iterator method {}",
            method
        ))),
    }
}
