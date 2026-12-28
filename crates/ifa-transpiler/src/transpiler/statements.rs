//! # Statement Transpilation
//!
//! Transpiles Ifá-Lang statements to Rust code.

use super::core::{RustTranspiler, std_domain_from_name};
use ifa_types::ast::*;

impl RustTranspiler {
    /// Transpile the entire program
    pub fn transpile_program(&mut self, program: &Program) -> String {
        self.prepare_imports(program);
        self.prepare_globals(program);
        self.collect_signatures(program);
        let mut body = String::new();

        for stmt in &program.statements {
            body.push_str(&self.transpile_statement(stmt));
            body.push('\n');
        }

        let module_defs = if self.module_defs.is_empty() {
            String::new()
        } else {
            format!("{}\n", self.module_defs.join("\n"))
        };

        let uses = if self.uses.is_empty() {
            String::new()
        } else {
            self.uses.join("\n") + "\n"
        };

        // Build conditional imports
        let rand_import = if self.needs_rand {
            "use rand::Rng;\n"
        } else {
            ""
        };

        // Generate main function with async support if needed
        let main_fn = if self.has_async {
            "#[tokio::main]\nasync fn main()"
        } else {
            "fn main()"
        };

        let std_bridge_defs = if self.needs_std_bridge {
            r#"
fn __to_vm_val(v: &IfaValue) -> ifa_vm::IfaValue {
    match v {
        IfaValue::Int(n) => ifa_vm::IfaValue::Int(*n),
        IfaValue::Float(n) => ifa_vm::IfaValue::Float(*n),
        IfaValue::Str(s) => ifa_vm::IfaValue::str(s.clone()),
        IfaValue::Bool(b) => ifa_vm::IfaValue::Bool(*b),
        IfaValue::List(items) => ifa_vm::IfaValue::list(items.iter().map(__to_vm_val).collect()),
        IfaValue::Map(m) => {
            let mut hm = std::collections::HashMap::new();
            for (k, val) in m {
                hm.insert(k.clone(), __to_vm_val(val));
            }
            ifa_vm::IfaValue::map(hm)
        }
        IfaValue::Ptr { epoch_id, offset } => ifa_vm::IfaValue::ptr(*epoch_id, *offset),
        IfaValue::Resource(id) => {
            ifa_vm::IfaValue::Resource(std::sync::Arc::new(ifa_vm::ifa_types::ResourceToken(*id)))
        }
        IfaValue::Ire(inner) => ifa_vm::IfaValue::Result(Box::new(
            ifa_vm::ifa_types::value_union::ResultPayload::Ire(__to_vm_val(inner)),
        )),
        IfaValue::Ibi(inner) => ifa_vm::IfaValue::Result(Box::new(
            ifa_vm::ifa_types::value_union::ResultPayload::Ibi(__to_vm_val(inner)),
        )),
        IfaValue::Nil => ifa_vm::IfaValue::Null,
        IfaValue::Fn(_) => ifa_vm::IfaValue::Null,
    }
}

fn __from_vm_val(v: ifa_vm::IfaValue) -> IfaValue {
    match v {
        ifa_vm::IfaValue::Null => IfaValue::Nil,
        ifa_vm::IfaValue::Bool(b) => IfaValue::Bool(b),
        ifa_vm::IfaValue::Int(n) => IfaValue::Int(n),
        ifa_vm::IfaValue::Float(n) => IfaValue::Float(n),
        ifa_vm::IfaValue::Str(s) => IfaValue::Str((*s).clone()),
        ifa_vm::IfaValue::List(l) => {
            IfaValue::List(l.borrow().iter().cloned().map(__from_vm_val).collect())
        }
        ifa_vm::IfaValue::Map(m) => {
            let mut bm = BTreeMap::new();
            for (k, val) in m.borrow().iter() {
                bm.insert(k.to_string(), __from_vm_val(val.clone()));
            }
            IfaValue::Map(bm)
        }
        ifa_vm::IfaValue::Set(s) => {
            IfaValue::List(s.iter().cloned().map(__from_vm_val).collect())
        }
        ifa_vm::IfaValue::Ptr(p) => IfaValue::Ptr {
            epoch_id: p.epoch_id,
            offset: p.offset,
        },
        ifa_vm::IfaValue::Resource(t) => IfaValue::Resource(t.0),
        ifa_vm::IfaValue::Result(res) => match *res {
            ifa_vm::ifa_types::value_union::ResultPayload::Ire(x) => {
                IfaValue::Ire(Box::new(__from_vm_val(x)))
            }
            ifa_vm::ifa_types::value_union::ResultPayload::Ibi(e) => {
                IfaValue::Ibi(Box::new(__from_vm_val(e)))
            }
        },
        _ => IfaValue::Nil,
    }
}

struct __IfaStdBridge {
    registry: ifa_std::vm_registry::StdRegistry,
    vm: ifa_vm::vm::IfaVM,
    bytecode: ifa_vm::bytecode::Bytecode,
}

impl __IfaStdBridge {
    fn new() -> Self {
        let mut caps = ifa_std::sandbox_shim::CapabilitySet::new();
        caps.grant_all();
        let mut registry = ifa_std::vm_registry::StdRegistry::new();
        registry.set_capabilities(caps);
        Self {
            registry,
            vm: ifa_vm::vm::IfaVM::new(),
            bytecode: ifa_vm::bytecode::Bytecode::new("aot"),
        }
    }
}

thread_local! {
    static __IFA_STD_BRIDGE: std::cell::RefCell<__IfaStdBridge> =
        std::cell::RefCell::new(__IfaStdBridge::new());
}

pub(crate) fn __ifa_call_odu(domain_id: u8, method: &str, args: &[IfaValue]) -> IfaValue {
    use ifa_vm::native::OduRegistry;
    let vm_args: Vec<ifa_vm::IfaValue> = args.iter().map(__to_vm_val).collect();
    __IFA_STD_BRIDGE.with(|cell| {
        let mut bridge = cell.borrow_mut();
        let __IfaStdBridge {
            ref registry,
            ref mut vm,
            ref bytecode,
        } = *bridge;
        let mut ctx = ifa_vm::native::VmContext { vm, bytecode };
        match registry.call(domain_id, method, vm_args, &mut ctx) {
            Ok(val) => __from_vm_val(val),
            Err(e) => panic!("Runtime error in Odù call {}.{}: {}", domain_id, method, e),
        }
    })
}
"#
        } else {
            ""
        };

        format!(
            r#"//! Generated by Ifá-Lang Transpiler
//! Àṣẹ - May it be so

use std::collections::BTreeMap;
{rand_import}
{uses}
{module_defs}
/// Ifá Value type for dynamic typing
#[derive(Clone)]
pub enum IfaValue {{
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    List(Vec<IfaValue>),
    Map(BTreeMap<String, IfaValue>),
    Ptr {{ epoch_id: u32, offset: u32 }},
    Resource(u64),
    Fn(std::sync::Arc<dyn Fn(Vec<IfaValue>) -> IfaValue + Send + Sync>),
    Ire(Box<IfaValue>),
    Ibi(Box<IfaValue>),
    Nil,
}}

impl std::fmt::Debug for IfaValue {{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{
        match self {{
            IfaValue::Int(v) => f.debug_tuple("Int").field(v).finish(),
            IfaValue::Float(v) => f.debug_tuple("Float").field(v).finish(),
            IfaValue::Str(v) => f.debug_tuple("Str").field(v).finish(),
            IfaValue::Bool(v) => f.debug_tuple("Bool").field(v).finish(),
            IfaValue::List(v) => f.debug_tuple("List").field(v).finish(),
            IfaValue::Map(v) => f.debug_tuple("Map").field(v).finish(),
            IfaValue::Ptr {{ epoch_id, offset }} => f.debug_struct("Ptr").field("epoch_id", epoch_id).field("offset", offset).finish(),
            IfaValue::Resource(v) => f.debug_tuple("Resource").field(v).finish(),
            IfaValue::Fn(_) => f.write_str("Fn(<closure>)"),
            IfaValue::Ire(v) => f.debug_tuple("Ire").field(v).finish(),
            IfaValue::Ibi(v) => f.debug_tuple("Ibi").field(v).finish(),
            IfaValue::Nil => f.write_str("Nil"),
        }}
    }}
}}

impl PartialEq for IfaValue {{
    fn eq(&self, other: &Self) -> bool {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => a == b,
            (IfaValue::Float(a), IfaValue::Float(b)) => a == b,
            (IfaValue::Str(a), IfaValue::Str(b)) => a == b,
            (IfaValue::Bool(a), IfaValue::Bool(b)) => a == b,
            (IfaValue::List(a), IfaValue::List(b)) => a == b,
            (IfaValue::Map(a), IfaValue::Map(b)) => a == b,
            (IfaValue::Ptr {{ epoch_id: e1, offset: o1 }}, IfaValue::Ptr {{ epoch_id: e2, offset: o2 }}) => e1 == e2 && o1 == o2,
            (IfaValue::Resource(a), IfaValue::Resource(b)) => a == b,
            (IfaValue::Fn(a), IfaValue::Fn(b)) => std::sync::Arc::ptr_eq(a, b),
            (IfaValue::Ire(a), IfaValue::Ire(b)) => a == b,
            (IfaValue::Ibi(a), IfaValue::Ibi(b)) => a == b,
            (IfaValue::Nil, IfaValue::Nil) => true,
            _ => false,
        }}
    }}
}}

impl PartialOrd for IfaValue {{
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => a.partial_cmp(b),
            (IfaValue::Float(a), IfaValue::Float(b)) => a.partial_cmp(b),
            (IfaValue::Str(a), IfaValue::Str(b)) => a.partial_cmp(b),
            _ => None,
        }}
    }}
}}

impl std::fmt::Display for IfaValue {{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{
        match self {{
            IfaValue::Int(n) => write!(f, "{{}}", n),
            IfaValue::Float(n) => write!(f, "{{}}", n),
            IfaValue::Str(s) => write!(f, "{{}}", s),
            IfaValue::Bool(b) => write!(f, "{{}}", if *b {{ "true" }} else {{ "false" }}),
            IfaValue::Nil => write!(f, "àìsí"),
            IfaValue::List(l) => write!(f, "{{:?}}", l),
            IfaValue::Map(m) => write!(f, "{{:?}}", m),
            IfaValue::Ptr {{ epoch_id, offset }} => write!(f, "<ptr:{{}}:{{}}>", epoch_id, offset),
            IfaValue::Resource(id) => write!(f, "<resource:{{}}>", id),
            IfaValue::Fn(_) => write!(f, "<fn>"),
            IfaValue::Ire(v) => write!(f, "Ire({{}})", v),
            IfaValue::Ibi(v) => write!(f, "Ibi({{}})", v),
        }}
    }}
}}

impl IfaValue {{
    pub fn is_truthy(&self) -> bool {{
        match self {{
            IfaValue::Bool(b) => *b,
            IfaValue::Int(n) => *n != 0,
            // Spec: Float(0.0) is falsy; NaN is falsy; all other floats are truthy.
            IfaValue::Float(f) => *f != 0.0 && !f.is_nan(),
            IfaValue::Str(s) => !s.is_empty(),
            IfaValue::List(l) => !l.is_empty(),
            IfaValue::Map(m) => !m.is_empty(),
            IfaValue::Ptr {{ .. }} => true,
            IfaValue::Resource(_) => true,
            IfaValue::Fn(_) => true,
            IfaValue::Ire(_) => true,
            IfaValue::Ibi(_) => false,
            IfaValue::Nil => false,
        }}
    }}

    pub fn call_fn(&self, args: Vec<IfaValue>) -> IfaValue {{
        match self {{
            IfaValue::Fn(f) => f(args),
            _ => panic!("Cannot call non-function value: {{:?}}", self),
        }}
    }}

    pub fn checked_cmp(&self, other: &Self) -> std::cmp::Ordering {{
        self.partial_cmp(other).unwrap_or_else(|| {{
            std::panic::panic_any(IfaValue::Str("TypeError: incompatible comparison".to_string()))
        }})
    }}

    pub fn as_int(&self) -> i64 {{
        match self {{
            IfaValue::Int(i) => *i,
            IfaValue::Float(f) => *f as i64,
            IfaValue::Bool(b) => if *b {{ 1 }} else {{ 0 }},
            _ => 0,
        }}
    }}

    pub fn pow(&self, other: &Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => {{
                if *b >= 0 {{
                    a.checked_pow(*b as u32).map(IfaValue::Int).unwrap_or_else(|| IfaValue::Float((*a as f64).powi(*b as i32)))
                }} else {{
                    IfaValue::Float((*a as f64).powi(*b as i32))
                }}
            }}
            (IfaValue::Float(a), IfaValue::Float(b)) => IfaValue::Float(a.powf(*b)),
            (IfaValue::Int(a), IfaValue::Float(b)) => IfaValue::Float((*a as f64).powf(*b)),
            (IfaValue::Float(a), IfaValue::Int(b)) => IfaValue::Float(a.powi(*b as i32)),
            _ => IfaValue::Nil,
        }}
    }}

    pub fn update_index(&mut self, idx: &IfaValue, op: fn(IfaValue, IfaValue) -> IfaValue, val: IfaValue) {{
        match self {{
            IfaValue::List(l) => {{
                if let IfaValue::Int(i) = idx {{
                    if *i >= 0 && (*i as usize) < l.len() {{
                        l[*i as usize] = op(l[*i as usize].clone(), val);
                    }}
                }}
            }}
            IfaValue::Map(m) => {{
                if let IfaValue::Str(k) = idx {{
                    if let Some(v) = m.get_mut(k) {{
                        *v = op(v.clone(), val);
                    }}
                }}
            }}
            _ => {{}}
        }}
    }}
}}

impl std::ops::Add for IfaValue {{
    type Output = Self;
    fn add(self, other: Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => a.checked_add(b).map(IfaValue::Int).unwrap_or(IfaValue::Float(a as f64 + b as f64)),
            (IfaValue::Float(a), IfaValue::Float(b)) => IfaValue::Float(a + b),
            (IfaValue::Int(a), IfaValue::Float(b)) => IfaValue::Float(a as f64 + b),
            (IfaValue::Float(a), IfaValue::Int(b)) => IfaValue::Float(a + b as f64),
            (IfaValue::Str(a), IfaValue::Str(b)) => IfaValue::Str(format!("{{}}{{}}", a, b)),
            (IfaValue::Ptr {{ epoch_id, offset }}, IfaValue::Int(d))
            | (IfaValue::Int(d), IfaValue::Ptr {{ epoch_id, offset }}) => {{
                let delta = i32::try_from(d).expect("Pointer offset out of range");
                let new_off = offset.checked_add_signed(delta).expect("Pointer offset overflow");
                IfaValue::Ptr {{ epoch_id, offset: new_off }}
            }}
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Sub for IfaValue {{
    type Output = Self;
    fn sub(self, other: Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => a.checked_sub(b).map(IfaValue::Int).unwrap_or(IfaValue::Float(a as f64 - b as f64)),
            (IfaValue::Float(a), IfaValue::Float(b)) => IfaValue::Float(a - b),
            (IfaValue::Int(a), IfaValue::Float(b)) => IfaValue::Float(a as f64 - b),
            (IfaValue::Float(a), IfaValue::Int(b)) => IfaValue::Float(a - b as f64),
            (IfaValue::Ptr {{ epoch_id, offset }}, IfaValue::Int(d)) => {{
                let delta = i32::try_from(d).ok().and_then(|v| v.checked_neg()).expect("Pointer offset out of range");
                let new_off = offset.checked_add_signed(delta).expect("Pointer offset underflow");
                IfaValue::Ptr {{ epoch_id, offset: new_off }}
            }}
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Mul for IfaValue {{
    type Output = Self;
    fn mul(self, other: Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => a.checked_mul(b).map(IfaValue::Int).unwrap_or(IfaValue::Float(a as f64 * b as f64)),
            (IfaValue::Float(a), IfaValue::Float(b)) => IfaValue::Float(a * b),
            (IfaValue::Int(a), IfaValue::Float(b)) => IfaValue::Float(a as f64 * b),
            (IfaValue::Float(a), IfaValue::Int(b)) => IfaValue::Float(a * b as f64),
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Div for IfaValue {{
    type Output = Self;
    fn div(self, other: Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => if b != 0 {{ IfaValue::Float(a as f64 / b as f64) }} else {{ std::panic::panic_any(IfaValue::Str("DivisionByZero".to_string())) }},
            (IfaValue::Float(a), IfaValue::Float(b)) => if b != 0.0 {{ IfaValue::Float(a / b) }} else {{ std::panic::panic_any(IfaValue::Str("DivisionByZero".to_string())) }},
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Rem for IfaValue {{
    type Output = Self;
    fn rem(self, other: Self) -> Self {{
        match (self, other) {{
            (IfaValue::Int(a), IfaValue::Int(b)) => if b != 0 {{ IfaValue::Int(a % b) }} else {{ IfaValue::Nil }},
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Neg for IfaValue {{
    type Output = Self;
    fn neg(self) -> Self {{
        match self {{
            IfaValue::Int(a) => IfaValue::Int(-a),
            IfaValue::Float(a) => IfaValue::Float(-a),
            _ => IfaValue::Nil,
        }}
    }}
}}

impl std::ops::Not for IfaValue {{
    type Output = Self;
    fn not(self) -> Self {{
        IfaValue::Bool(!self.is_truthy())
    }}
}}

struct __OponEpochsState {{
    next_id: u32,
    stack: Vec<u32>,
    chunks: BTreeMap<u32, Vec<IfaValue>>,
    static_mem: Vec<IfaValue>,
}}

impl __OponEpochsState {{
    fn new() -> Self {{
        Self {{
            next_id: 1,
            stack: Vec::new(),
            chunks: BTreeMap::new(),
            static_mem: Vec::new(),
        }}
    }}
}}

thread_local! {{
    static __OPON_EPOCHS: std::cell::RefCell<__OponEpochsState> = std::cell::RefCell::new(__OponEpochsState::new());
}}

struct __EpochGuard(u32);

impl Drop for __EpochGuard {{
    fn drop(&mut self) {{
        __OPON_EPOCHS.with(|cell| {{
            let mut st = cell.borrow_mut();
            if let Some(pos) = st.stack.iter().rposition(|&id| id == self.0) {{
                st.stack.remove(pos);
            }}
            st.chunks.remove(&self.0);
        }});
    }}
}}

fn __ebo_begin() -> __EpochGuard {{
    __OPON_EPOCHS.with(|cell| {{
        let mut st = cell.borrow_mut();
        let id = st.next_id;
        st.next_id = id.checked_add(1).expect("Ẹbọ epoch ID overflow");
        st.chunks.insert(id, Vec::new());
        st.stack.push(id);
        __EpochGuard(id)
    }})
}}

fn __opon_alloc(val: IfaValue) -> IfaValue {{
    if matches!(val, IfaValue::Ptr {{ .. }}) {{
        panic!("Cannot store Ptr into Opon memory (second-class pointer rule)");
    }}
    __OPON_EPOCHS.with(|cell| {{
        let mut st = cell.borrow_mut();
        if let Some(&epoch_id) = st.stack.last() {{
            let chunk = st.chunks.get_mut(&epoch_id).expect("Inactive epoch");
            let offset = u32::try_from(chunk.len()).expect("Epoch chunk overflow");
            chunk.push(val);
            IfaValue::Ptr {{ epoch_id, offset }}
        }} else {{
            let offset = u32::try_from(st.static_mem.len()).expect("Static Opon overflow");
            st.static_mem.push(val);
            IfaValue::Ptr {{ epoch_id: 0, offset }}
        }}
    }})
}}

fn __opon_load(ptr: IfaValue) -> IfaValue {{
    match ptr {{
        IfaValue::Ptr {{ epoch_id, offset }} => {{
            if epoch_id == 0 && offset >= 0x4000_0000 {{
                return IfaValue::Int(0);
            }}
            __OPON_EPOCHS.with(|cell| {{
                let st = cell.borrow();
                if epoch_id == 0 {{
                    st.static_mem
                        .get(offset as usize)
                        .cloned()
                        .unwrap_or_else(|| panic!("Dangling or out-of-bounds pointer <ptr:0:{{}}>", offset))
                }} else {{
                    st.chunks
                        .get(&epoch_id)
                        .and_then(|c| c.get(offset as usize))
                        .cloned()
                        .unwrap_or_else(|| panic!("Dangling or out-of-bounds pointer <ptr:{{}}:{{}}>", epoch_id, offset))
                }}
            }})
        }}
        _ => panic!("Expected Ptr for dereference"),
    }}
}}
{std_bridge_defs}
{main_fn} {{
{body}
    println!("\nÀṣẹ! (Success)");
}}
"#
        )
    }

    /// Transpile a single statement
    pub fn transpile_statement(&mut self, stmt: &Statement) -> String {
        let indent = self.indent_str();
        let span = stmt.span();
        let line_marker = if span.line > 0 {
            format!("{}// @ifa line:{} col:{}\n", indent, span.line, span.column)
        } else {
            String::new()
        };
        let body = self.transpile_statement_inner(stmt, &indent);
        if line_marker.is_empty() {
            body
        } else {
            format!("{}{}", line_marker, body)
        }
    }

    fn transpile_statement_inner(&mut self, stmt: &Statement, indent: &str) -> String {
        match stmt {
            Statement::VarDecl {
                name,
                value,
                visibility,
                ..
            } => {
                let m_name = self.mangle_identifier(name);
                let val = self.transpile_expression(value);
                if self.global_vars.contains(name) {
                    format!(
                        "{indent}__IFA_GLOBAL_{m_name}.with(|v| *v.borrow_mut() = {val});",
                        indent = indent,
                        m_name = m_name,
                        val = val
                    )
                } else if self.in_module {
                    format!(
                        "{indent}compile_error!(\"ifa build: class-level variables are not supported\");",
                        indent = indent
                    )
                } else {
                    format!(
                        "{}{}let mut {} = {};",
                        indent,
                        self.visibility_prefix(*visibility),
                        m_name,
                        val
                    )
                }
            }

            Statement::Const {
                name,
                value,
                visibility,
                ..
            } => {
                let m_name = self.mangle_identifier(name);
                let val = self.transpile_expression(value);
                if self.global_vars.contains(name) {
                    format!(
                        "{indent}__IFA_GLOBAL_{m_name}.with(|v| *v.borrow_mut() = {val});",
                        indent = indent,
                        m_name = m_name,
                        val = val
                    )
                } else if self.in_module {
                    format!(
                        "{indent}compile_error!(\"ifa build: class-level constants are not supported\");",
                        indent = indent
                    )
                } else {
                    format!(
                        "{}{}let {} = {};",
                        indent,
                        self.visibility_prefix(*visibility),
                        m_name,
                        val
                    )
                }
            }

            Statement::Alias { name, .. } => format!("{}/* Alias created for {} */", indent, name),

            Statement::AssertType {
                value, type_hint, ..
            } => {
                let val = self.transpile_expression(value);
                // The transpiler doesn't enforce runtime types yet, just pass through or ignore
                format!(
                    "{indent}/* assert_type_transpiled({val}, {:?}) */",
                    type_hint,
                    indent = indent,
                    val = val
                )
            }

            Statement::Assignment { target, value, .. } => {
                let val = self.transpile_expression(value);
                match target {
                    AssignTarget::Dereference(expr) => {
                        let ptr_expr = self.transpile_expression(expr);
                        format!(
                            "{indent}if let IfaValue::Ptr(p) = {ptr_expr} {{\n{indent}    let mut inner = p.lock().unwrap();\n{indent}    *inner = {val};\n{indent}}}"
                        )
                    }
                    AssignTarget::Field { object, fields } => {
                        let m_obj = self.mangle_identifier(object);
                        if fields.len() == 1 {
                            format!(
                                "{indent}if let IfaValue::Map(ref mut m) = {m_obj} {{ m.insert(\"{}\".into(), {val}); }}",
                                fields[0]
                            )
                        } else {
                            format!("{indent}/* nested field assignment */")
                        }
                    }
                    _ => {
                        let target_str = self.transpile_assign_target(target);
                        if target_str.starts_with("__GLOBAL__") {
                            let m_name = target_str.strip_prefix("__GLOBAL__").unwrap();
                            format!(
                                "{indent}{}.with(|v| *v.borrow_mut() = {});",
                                m_name,
                                val,
                                indent = indent
                            )
                        } else {
                            format!("{indent}{} = {};", target_str, val, indent = indent)
                        }
                    }
                }
            }

            Statement::Instruction { call, .. } => {
                let call_str = self.transpile_odu_call(call);
                format!("{}{};", indent, call_str)
            }

            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let cond = self.transpile_expression(condition);
                let mut result = format!("{}if ({}).is_truthy() {{\n", indent, cond);

                self.indent += 1;
                for s in then_body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;

                result.push_str(&format!("{}}}", indent));

                if let Some(else_stmts) = else_body {
                    result.push_str(" else {\n");
                    self.indent += 1;
                    for s in else_stmts {
                        result.push_str(&self.transpile_statement(s));
                        result.push('\n');
                    }
                    self.indent -= 1;
                    result.push_str(&format!("{}}}", indent));
                }

                result
            }

            Statement::While {
                condition, body, ..
            } => {
                let cond = self.transpile_expression(condition);
                let mut result = format!("{}while ({}).is_truthy() {{\n", indent, cond);

                self.indent += 1;
                for s in body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;

                result.push_str(&format!("{}}}", indent));
                result
            }

            Statement::For {
                var,
                iterable,
                body,
                ..
            } => {
                let iter = self.transpile_expression(iterable);
                let m_var = self.mangle_identifier(var);
                let mut result = format!(
                    "{}let __iter_items: Vec<IfaValue> = match {} {{\n\
                     {}    IfaValue::List(items) => items,\n\
                     {}    IfaValue::Str(s) => s.chars().map(|c| IfaValue::Str(c.to_string())).collect(),\n\
                     {}    other => panic!(\"Cannot iterate over {{:?}} in for loop (maps require Ogunda.awon_kokoro)\", other),\n\
                     {}}};\n\
                     {}for {} in __iter_items {{\n",
                    indent, iter, indent, indent, indent, indent, indent, m_var
                );

                self.indent += 1;
                for s in body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;

                result.push_str(&format!("{}}}", indent));
                result
            }

            Statement::Match {
                condition, arms, ..
            } => {
                let cond = self.transpile_expression(condition);
                let mut result = format!("{}let cond_val = {};\n", indent, cond);

                for (i, arm) in arms.iter().enumerate() {
                    let prefix = if i == 0 { "if" } else { "else if" };
                    let condition = match &arm.pattern {
                        MatchPattern::Literal(expr) => {
                            format!("cond_val == {}", self.transpile_expression(expr))
                        }
                        MatchPattern::Range { start, end } => {
                            let s = self.transpile_expression(start);
                            let e = self.transpile_expression(end);
                            format!("cond_val >= {} && cond_val <= {}", s, e)
                        }
                        MatchPattern::Ire(_) => "matches!(&cond_val, IfaValue::Ire(_))".to_string(),
                        MatchPattern::Ibi(_) => "matches!(&cond_val, IfaValue::Ibi(_))".to_string(),
                        MatchPattern::List(bindings) => format!(
                            "matches!(&cond_val, IfaValue::List(l) if l.len() == {})",
                            bindings.len()
                        ),
                        MatchPattern::Variant {
                            enum_name,
                            variant_name,
                            bindings,
                        } => format!(
                            "matches!(&cond_val, IfaValue::Map(m) if m.get(\"__enum\") == Some(&IfaValue::str(\"{}\")) && m.get(\"__variant\") == Some(&IfaValue::str(\"{}\")) && matches!(m.get(\"__fields\"), Some(IfaValue::List(f)) if f.len() == {}))",
                            enum_name,
                            variant_name,
                            bindings.len()
                        ),
                        MatchPattern::Wildcard => "true".to_string(),
                    };

                    let full_cond = if let Some(guard_expr) = &arm.guard {
                        format!(
                            "({}) && ({})",
                            condition,
                            self.transpile_expression(guard_expr)
                        )
                    } else {
                        condition
                    };

                    result.push_str(&format!("{}{} {} {{\n", indent, prefix, full_cond));
                    self.indent += 1;
                    let arm_indent = self.indent_str();
                    match &arm.pattern {
                        MatchPattern::Ire(Some(var)) => {
                            let m_var = self.mangle_identifier(var);
                            result.push_str(&format!(
                                "{}let {} = if let IfaValue::Ire(__v) = &cond_val {{ __v.as_ref().clone() }} else {{ unreachable!() }};\n",
                                arm_indent, m_var
                            ));
                        }
                        MatchPattern::Ibi(Some(var)) => {
                            let m_var = self.mangle_identifier(var);
                            result.push_str(&format!(
                                "{}let {} = if let IfaValue::Ibi(__v) = &cond_val {{ __v.as_ref().clone() }} else {{ unreachable!() }};\n",
                                arm_indent, m_var
                            ));
                        }
                        MatchPattern::List(bindings) => {
                            for (idx, binding) in bindings.iter().enumerate() {
                                if let Some(var) = binding {
                                    let m_var = self.mangle_identifier(var);
                                    result.push_str(&format!(
                                        "{}let {} = if let IfaValue::List(__l) = &cond_val {{ __l[{}].clone() }} else {{ unreachable!() }};\n",
                                        arm_indent, m_var, idx
                                    ));
                                }
                            }
                        }
                        MatchPattern::Variant { bindings, .. } => {
                            for (idx, binding) in bindings.iter().enumerate() {
                                if let Some(var) = binding {
                                    let m_var = self.mangle_identifier(var);
                                    result.push_str(&format!(
                                        "{}let {} = if let IfaValue::Map(__m) = &cond_val {{ if let Some(IfaValue::List(__f)) = __m.get(\"__fields\") {{ __f[{}].clone() }} else {{ unreachable!() }} }} else {{ unreachable!() }};\n",
                                        arm_indent, m_var, idx
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                    for s in &arm.body {
                        result.push_str(&self.transpile_statement(s));
                        result.push('\n');
                    }
                    self.indent -= 1;
                    result.push_str(&format!("{}}}\n", indent));
                }
                result.trim_end().to_string()
            }

            Statement::Return { value, .. } => {
                if self.fn_depth > 0 {
                    if let Some(v) = value {
                        format!("{}return {};", indent, self.transpile_expression(v))
                    } else {
                        format!("{}return IfaValue::Nil;", indent)
                    }
                } else if let Some(v) = value {
                    format!(
                        "{}{{ let __ret = {}; if !matches!(__ret, IfaValue::Nil) {{ println!(\"{{}}\", __ret); }} return; }}",
                        indent,
                        self.transpile_expression(v)
                    )
                } else {
                    format!("{}return;", indent)
                }
            }

            Statement::EseDef {
                name,
                params,
                return_type: _,
                body,
                visibility,
                effects,
                is_iranti,
                ..
            } => {
                let vis = self.visibility_prefix(*visibility);
                let is_async = effects.contains(&ifa_types::ast::Effect::Async);
                let async_kw = if is_async {
                    self.has_async = true;
                    "async "
                } else {
                    ""
                };
                let params_str: Vec<String> = params
                    .iter()
                    .map(|p| format!("{}: IfaValue", p.name))
                    .collect();
                let mut result = format!(
                    "{}{}{}fn {}({}) -> IfaValue {{\n",
                    indent,
                    vis,
                    async_kw,
                    self.mangle_identifier(name),
                    params_str.join(", ")
                );

                self.indent += 1;
                self.fn_depth += 1;
                if *is_iranti && !is_async {
                    let inner_indent = self.indent_str();
                    let key_expr = if params.is_empty() {
                        "String::new()".to_string()
                    } else {
                        let args_tuple = params
                            .iter()
                            .map(|p| format!("&{}", p.name))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("format!(\"{{:?}}\", ({},))", args_tuple)
                    };
                    result.push_str(&format!(
                        "{}thread_local! {{ static __MEMO: std::cell::RefCell<std::collections::HashMap<String, IfaValue>> = std::cell::RefCell::new(std::collections::HashMap::new()); }}\n",
                        inner_indent
                    ));
                    result.push_str(&format!("{}let __memo_key = {};\n", inner_indent, key_expr));
                    result.push_str(&format!(
                        "{}if let Some(__cached) = __MEMO.with(|m| m.borrow().get(&__memo_key).cloned()) {{ return __cached; }}\n",
                        inner_indent
                    ));
                    result.push_str(&format!(
                        "{}let __memo_res: IfaValue = (|| -> IfaValue {{\n",
                        inner_indent
                    ));
                    self.indent += 1;
                    for s in body {
                        result.push_str(&self.transpile_statement(s));
                        result.push('\n');
                    }
                    result.push_str(&format!("{}IfaValue::Nil\n", self.indent_str()));
                    self.indent -= 1;
                    result.push_str(&format!("{}}})();\n", inner_indent));
                    result.push_str(&format!(
                        "{}__MEMO.with(|m| m.borrow_mut().insert(__memo_key, __memo_res.clone()));\n",
                        inner_indent
                    ));
                    result.push_str(&format!("{}__memo_res\n", inner_indent));
                } else {
                    for s in body {
                        result.push_str(&self.transpile_statement(s));
                        result.push('\n');
                    }
                    result.push_str(&format!("{}IfaValue::Nil\n", self.indent_str()));
                }
                self.fn_depth -= 1;
                self.indent -= 1;

                result.push_str(&format!("{}}}", indent));
                result
            }

            Statement::StructDef { .. } => String::new(),

            Statement::EnumDef { name, variants, .. } => {
                let m_name = self.mangle_identifier(name);
                let mut entries = Vec::new();
                for v in variants {
                    if v.fields.is_empty() {
                        entries.push(format!(
                            "__enum_map.insert(\"{}\".into(), IfaValue::map({{ let mut __vm = std::collections::HashMap::new(); __vm.insert(\"__enum\".into(), IfaValue::str(\"{}\")); __vm.insert(\"__variant\".into(), IfaValue::str(\"{}\")); __vm.insert(\"__fields\".into(), IfaValue::list(vec![])); __vm }}));",
                            v.name, name, v.name
                        ));
                    }
                }
                format!(
                    "{}let mut {m_name} = {{ let mut __enum_map = std::collections::HashMap::new(); {} IfaValue::map(__enum_map) }};",
                    indent,
                    entries.join(" ")
                )
            }

            Statement::Import { path, names, .. } => {
                if self.handle_import(path, names) {
                    format!("{}// import handled", indent)
                } else {
                    format!(
                        "{}compile_error!(\"ifa build: module '{:?}' not found or failed to parse\");",
                        indent, path
                    )
                }
            }

            Statement::Ase { .. } => {
                format!("{}std::process::exit(0);", indent)
            }

            Statement::Abo { .. } => {
                format!("{}// Strict mode directive", indent)
            }

            Statement::Taboo { source, target, .. } => {
                format!(
                    "{}/* TABOO enforcement: {} restricts {} */",
                    indent, source, target
                )
            }

            Statement::Ewo {
                condition, message, ..
            } => {
                let cond = self.transpile_expression(condition);
                let msg = message
                    .clone()
                    .unwrap_or_else(|| "Assertion failed".to_string());
                format!("{}assert(({}).is_truthy(), \"{}\");", indent, cond, msg)
            }

            Statement::Ori { limit_ms, .. } => {
                format!(
                    "{indent}compile_error!(\"ifa-transpiler: #ori {limit_ms}ms is VM-only (use `ifa run` instead of `ifa build`)\");"
                )
            }

            Statement::Opon { size, .. } => {
                format!(
                    "{indent}compile_error!(\"ifa-transpiler: #opon {size} is VM-only (use `ifa run` instead of `ifa build`)\");"
                )
            }

            Statement::Expr { expr, .. } => {
                format!("{}{};", indent, self.transpile_expression(expr))
            }

            Statement::Ebo {
                offering,
                body: None,
                ..
            } => {
                let val = self.transpile_expression(offering);
                format!(
                    r#"{}{{
    // Ẹbọ: Reactive aspect initialized
    let _ebo_state = std::sync::Arc::new(std::sync::Mutex::new({}));
}}"#,
                    indent, val
                )
            }

            Statement::Ebo {
                offering,
                body: Some(body_stmts),
                ..
            } => {
                let name_expr = self.transpile_expression(offering);
                let mut result = format!("{}{{\n", indent);
                self.indent += 1;
                let inner_indent = "    ".repeat(self.indent);
                result.push_str(&format!("{}let _ = {};\n", inner_indent, name_expr));
                result.push_str(&format!(
                    "{}let _ebo_guard = __ebo_begin();\n",
                    inner_indent
                ));
                for s in body_stmts {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;
                result.push_str(&format!("{}}}", indent));
                result
            }

            Statement::Defer { body, .. } => {
                let mut result = format!("{}defer!(|| {{\n", indent);
                self.indent += 1;
                for s in body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;
                result.push_str(&format!("{}}})", indent));
                result
            }

            Statement::Ailewu { body, .. } => {
                let was_in_ailewu = self.in_ailewu;
                self.in_ailewu = true;
                let mut result = format!("{}{{\n", indent);
                self.indent += 1;
                for s in body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;
                self.in_ailewu = was_in_ailewu;
                result.push_str(&format!("{}}}", indent));
                result
            }

            Statement::Yield { duration, .. } => {
                let dur = self.transpile_expression(duration);
                format!(
                    r#"{indent}{{
{indent}    let __ifa_yield_duration = {dur};
{indent}    match __ifa_yield_duration {{
{indent}        IfaValue::Int(micros) if micros > 0 => std::thread::sleep(std::time::Duration::from_micros(micros as u64)),
{indent}        IfaValue::Int(_) => (), // jowo 0: yield immediately / no duration hint
{indent}        _ => eprintln!("Runtime Error: Yield duration must be an Int (microseconds)"),
{indent}    }}
{indent}}}"#,
                    indent = indent,
                    dur = dur
                )
            }

            Statement::Update {
                target, op, value, ..
            } => {
                let op_fn = match op {
                    UpdateOp::AddAssign => "std::ops::Add::add",
                    UpdateOp::SubAssign => "std::ops::Sub::sub",
                    UpdateOp::MulAssign => "std::ops::Mul::mul",
                    UpdateOp::DivAssign => "std::ops::Div::div",
                    UpdateOp::ModAssign => "std::ops::Rem::rem",
                };
                let val_expr = match value {
                    Some(expr) => self.transpile_expression(expr),
                    None => "IfaValue::Int(1)".to_string(), // ++ or --
                };

                match target {
                    AssignTarget::Variable(name) => {
                        let m_name = self.mangle_identifier(name);
                        if self.global_vars.contains(name) {
                            format!(
                                "{indent}__IFA_GLOBAL_{name}.with(|v| {{\n{indent}    let new_val = {op_fn}(v.borrow().clone(), {val});\n{indent}    *v.borrow_mut() = new_val;\n{indent}}});",
                                indent = indent,
                                name = m_name,
                                op_fn = op_fn,
                                val = val_expr
                            )
                        } else {
                            format!(
                                "{indent}{name} = {op_fn}({name}.clone(), {val});",
                                indent = indent,
                                name = m_name,
                                op_fn = op_fn,
                                val = val_expr
                            )
                        }
                    }
                    AssignTarget::Index { name, index } => {
                        let name_mangled = self.mangle_identifier(name);
                        let idx_expr = self.transpile_expression(index);
                        format!(
                            "{indent}{name}.update_index(&{idx}, {op_fn}, {val});",
                            indent = indent,
                            name = name_mangled,
                            idx = idx_expr,
                            op_fn = op_fn,
                            val = val_expr
                        )
                    }
                    AssignTarget::Field { object, fields } => {
                        let m_obj = self.mangle_identifier(object);
                        if fields.len() == 1 {
                            format!(
                                "{indent}if let IfaValue::Map(ref mut m) = {m_obj} {{ let cur = m.get(\"{}\").cloned().unwrap_or(IfaValue::Nil); m.insert(\"{}\".into(), {op_fn}(cur, {val_expr})); }}",
                                fields[0], fields[0]
                            )
                        } else {
                            format!("{indent}/* nested field update */")
                        }
                    }
                    AssignTarget::Dereference(expr) => {
                        let ptr_expr = self.transpile_expression(expr);
                        format!(
                            "{indent}if let IfaValue::Ptr(p) = {ptr_expr} {{\n{indent}    let mut inner = p.lock().unwrap();\n{indent}    let new_val = {op_fn}(inner.clone(), {val});\n{indent}    *inner = new_val;\n{indent}}}",
                            indent = indent,
                            ptr_expr = ptr_expr,
                            op_fn = op_fn,
                            val = val_expr
                        )
                    }
                }
            }

            Statement::Try {
                try_body,
                catch_var,
                catch_body,
                finally_body,
                ..
            } => {
                let mut result = format!(
                    "{}let _try_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {{\n",
                    indent
                );
                self.indent += 1;
                for s in try_body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;
                result.push_str(&format!("{}}}));\n", indent));

                result.push_str(&format!("{}if let Err(_err) = _try_result {{\n", indent));
                self.indent += 1;
                result.push_str(&format!("{}let {} = if let Some(ifa_val) = _err.downcast_ref::<IfaValue>() {{ ifa_val.clone() }} else {{ IfaValue::Str(format!(\"{{:?}}\", _err)) }};\n", self.indent_str(), self.mangle_identifier(catch_var)));
                for s in catch_body {
                    result.push_str(&self.transpile_statement(s));
                    result.push('\n');
                }
                self.indent -= 1;
                result.push_str(&format!("{}}}\n", indent));

                if let Some(finally_stmts) = finally_body {
                    result.push_str(&format!("{}// Finally block\n", indent));
                    result.push_str(&format!("{}let _ = || {{\n", indent));
                    self.indent += 1;
                    for s in finally_stmts {
                        result.push_str(&self.transpile_statement(s));
                        result.push('\n');
                    }
                    self.indent -= 1;
                    result.push_str(&format!("{}}}();\n", indent));
                }
                result
            }

            // K1: break/continue — native Rust keywords; exact transpilation
            Statement::Break { .. } => format!("{}break;", indent),
            Statement::Continue { .. } => format!("{}continue;", indent),

            Statement::Throw { value, .. } => {
                let val_str = self.transpile_expression(value);
                format!("{}std::panic::panic_any({});", indent, val_str)
            }

            Statement::IwaDef(_) => {
                // Iwa Definitions are purely for static typing
                String::new()
            }
        }
    }

    /// Transpile assignment target
    pub fn transpile_assign_target(&mut self, target: &AssignTarget) -> String {
        match target {
            AssignTarget::Variable(name) => {
                let m_name = self.mangle_identifier(name);
                if self.global_vars.contains(name) {
                    // This generates a string that needs special handling in Statement::Assignment,
                    // but transpile_assign_target normally just returns a string to be suffixed with ` = value;`.
                    // Wait, this is tricky. `VAR.with(|v| *v.borrow_mut()) = val;` is valid Rust if `borrow_mut()` returns a `RefMut`.
                    // Yes, `*v.borrow_mut() = val;` is valid! So returning `*VAR.with(|v| v.borrow_mut())` doesn't work directly because `RefMut` doesn't live long enough for `*foo = bar`.
                    // Actually `VAR.with(|v| *v.borrow_mut() = val)` is what we need.
                    // Let me change how Statement::Assignment uses this.
                    // Actually, if we return `__GLOBAL__m_name` we can intercept it in `Statement::Assignment`.
                    format!("__GLOBAL____IFA_GLOBAL_{}", m_name)
                } else {
                    m_name
                }
            }
            AssignTarget::Index { name, index } => {
                format!(
                    "{}[{}]",
                    self.mangle_identifier(name),
                    self.transpile_expression(index)
                )
            }
            AssignTarget::Field { .. } | AssignTarget::Dereference(_) => {
                "/* Handled directly in assignment logic */".to_string()
            }
        }
    }

    fn prepare_imports(&mut self, program: &Program) {
        for stmt in &program.statements {
            if let Statement::Import { path, names, .. } = stmt {
                self.handle_import(path, names);
            }
        }
    }

    fn prepare_globals(&mut self, program: &Program) {
        // Collect root-level variables and emit thread_local! definitions initialized to Nil.
        for stmt in &program.statements {
            match stmt {
                Statement::VarDecl { name, .. } | Statement::Const { name, .. } => {
                    // Assuming root level if we are not inside an `odu` block or function
                    if !self.in_module {
                        let m_name = self.mangle_identifier(name);
                        self.global_vars.insert(name.clone());
                        self.module_defs.push(format!(
                            "thread_local! {{ static __IFA_GLOBAL_{}: std::cell::RefCell<IfaValue> = std::cell::RefCell::new(IfaValue::Nil); }}",
                            m_name
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_import(&mut self, path: &[String], names: &Option<Vec<String>>) -> bool {
        let is_std = path.first().map(|p| p == "std").unwrap_or(false);
        if is_std {
            let domain_name = path.last().cloned().unwrap_or_default();
            if let Some(domain) = std_domain_from_name(&domain_name) {
                if let Some(names) = names {
                    for name in names {
                        self.std_named.insert(name.clone(), domain);
                    }
                } else {
                    let module_name = path.last().cloned().unwrap_or_else(|| "module".into());
                    self.std_modules.insert(module_name, domain);
                }
            }
            return true;
        }

        // Custom module resolution (matches ModuleResolver: `<parts>.ifa`, then `<parts>/mod.ifa`)
        if let Some(base_path) = &self.base_path {
            let mut dir_path = base_path.clone();
            for part in path {
                dir_path.push(part);
            }
            let file_candidate = dir_path.with_extension("ifa");
            let mod_candidate = dir_path.join("mod.ifa");
            let file_path = if file_candidate.exists() {
                file_candidate
            } else {
                mod_candidate
            };

            let module_name = path.last().cloned().unwrap_or_else(|| "module".into());
            if self.parsed_modules.contains(&module_name) {
                return true; // Already imported
            }

            if let Ok(source) = std::fs::read_to_string(&file_path)
                && let Ok(program) = ifa_parser::parse(&source)
            {
                self.parsed_modules.insert(module_name.clone());
                self.module_aliases.insert(module_name.clone());

                let mut sub = RustTranspiler::new();
                sub.base_path = self.base_path.clone();
                sub.parsed_modules = self.parsed_modules.clone();

                let code = sub.transpile_module(&program, &module_name);

                self.has_async |= sub.has_async;
                self.needs_tokio |= sub.needs_tokio;
                self.needs_reqwest |= sub.needs_reqwest;
                self.needs_rand |= sub.needs_rand;
                self.needs_std_bridge |= sub.needs_std_bridge;

                for pm in sub.parsed_modules {
                    self.parsed_modules.insert(pm);
                }
                for (name, content) in sub.external_modules {
                    self.external_modules.insert(name, content);
                }

                self.external_modules
                    .insert(format!("{}.rs", module_name), code);
                self.module_defs.push(format!("pub mod {};", module_name));
                return true;
            }
        }
        false
    }

    pub fn transpile_module(&mut self, program: &Program, _module_name: &str) -> String {
        self.in_module = true;
        self.prepare_imports(program);
        self.prepare_globals(program);
        let mut body = String::new();
        for stmt in &program.statements {
            body.push_str(&self.transpile_statement(stmt));
            body.push('\n');
        }
        let sub_modules = if self.module_defs.is_empty() {
            String::new()
        } else {
            self.module_defs.join("\n")
        };

        format!("use crate::IfaValue;\n{}\n{}", sub_modules, body)
    }

    pub fn collect_signatures(&mut self, program: &Program) {
        for stmt in &program.statements {
            self.collect_signatures_stmt(stmt);
        }
    }

    fn collect_signatures_stmt(&mut self, stmt: &Statement) {
        match stmt {
            Statement::Alias { name, target, .. } => {
                self.aliases.insert(name.clone(), target.clone());
            }
            Statement::EseDef {
                name,
                params,
                return_type: _,
                body,
                ..
            } => {
                self.fn_signatures.insert(name.clone(), params.clone());
                for s in body {
                    self.collect_signatures_stmt(s);
                }
            }
            Statement::EnumDef { .. } => {}
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                for s in then_body {
                    self.collect_signatures_stmt(s);
                }
                if let Some(eb) = else_body {
                    for s in eb {
                        self.collect_signatures_stmt(s);
                    }
                }
            }
            Statement::While { body, .. } => {
                for s in body {
                    self.collect_signatures_stmt(s);
                }
            }
            Statement::For { body, .. } => {
                for s in body {
                    self.collect_signatures_stmt(s);
                }
            }
            Statement::Try {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                for s in try_body {
                    self.collect_signatures_stmt(s);
                }
                for s in catch_body {
                    self.collect_signatures_stmt(s);
                }
                if let Some(fb) = finally_body {
                    for s in fb {
                        self.collect_signatures_stmt(s);
                    }
                }
            }
            Statement::Ebo {
                body: Some(body), ..
            }
            | Statement::Ailewu { body, .. }
            | Statement::Defer { body, .. } => {
                for s in body {
                    self.collect_signatures_stmt(s);
                }
            }
            Statement::Match { arms, .. } => {
                for arm in arms {
                    for s in &arm.body {
                        self.collect_signatures_stmt(s);
                    }
                }
            }
            _ => {}
        }
    }
}
