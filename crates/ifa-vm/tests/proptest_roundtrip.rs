#![cfg(feature = "std")]

use ifa_compiler::Compiler;
use ifa_parser::parse;
use ifa_types::IfaValue;
use ifa_vm::IfaVM;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_ifa_value_int_bincode_roundtrip(n in any::<i64>()) {
        let v = IfaValue::Int(n);
        let bytes = bincode::serialize(&v).unwrap();
        let decoded: IfaValue = bincode::deserialize(&bytes).unwrap();
        prop_assert_eq!(decoded, v);
    }

    #[test]
    fn prop_ifa_value_str_bincode_roundtrip(s in ".*") {
        let v = IfaValue::str(&s);
        let bytes = bincode::serialize(&v).unwrap();
        let decoded: IfaValue = bincode::deserialize(&bytes).unwrap();
        prop_assert_eq!(decoded, v);
    }

    #[test]
    fn prop_vm_addition_matches_i64(a in -1_000_000i64..1_000_000i64, b in -1_000_000i64..1_000_000i64) {
        let src = format!("ayanmo r = ({}) + ({});", a, b);
        let program = parse(&src).unwrap();
        let bytecode = Compiler::new("prop_add").compile(&program).unwrap();
        let mut vm = IfaVM::new();
        vm.execute(&bytecode).unwrap();
        prop_assert_eq!(vm.get_global("r").cloned(), Some(IfaValue::Int(a + b)));
    }
}

