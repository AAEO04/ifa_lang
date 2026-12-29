//! # LeetCode Smoke Tests
//!
//! End-to-end verification of core algorithmic building blocks in Ifá-Lang:
//! - HashMap (`Map`) lookup/insertion (LeetCode #1: Two Sum)
//! - Bitwise operators `&`, `|`, `^`, `<<`, `>>` (LeetCode #136: Single Number + bitmasks)
//! - `struct` definitions, constructors, and field mutation (LeetCode #226: Invert Binary Tree)

use ifa_std::vm_registry::StdRegistry;
use ifa_vm::{IfaVM, IfaValue};

fn run_and_get(code: &str, var: &str) -> Result<IfaValue, String> {
    let program = ifa_parser::parse(code).map_err(|e| e.to_string())?;
    let baba = ifa_babalawo::check_program(&program, "leetcode_smoke.ifa");
    if baba.has_errors() {
        return Err(baba.format_compact());
    }

    let bytecode = ifa_compiler::compile(code).map_err(|e| e.to_string())?;
    let registry = StdRegistry::new();
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    vm.execute(&bytecode).map_err(|e| e.to_string())?;
    vm.get_global(var)
        .cloned()
        .ok_or_else(|| format!("Variable {} not found", var))
}

#[test]
fn test_leetcode_1_two_sum() {
    let src = r#"
        ese two_sum(nums, target) {
            ayanmo seen = {};
            ayanmo i = 0;
            nigba (i < Ogunda.len(nums)) {
                ayanmo comp = "" + (target - nums[i]);
                ti (seen[comp] != nil) {
                    pada [seen[comp], i];
                }
                seen["" + nums[i]] = i;
                i = i + 1;
            }
            pada [];
        }

        ayanmo ans = two_sum([2, 7, 11, 15], 9);
        ayanmo i0 = ans[0];
        ayanmo i1 = ans[1];
    "#;
    assert_eq!(run_and_get(src, "i0").unwrap(), IfaValue::Int(0));
    assert_eq!(run_and_get(src, "i1").unwrap(), IfaValue::Int(1));
}

#[test]
fn test_leetcode_136_single_number_and_bitwise() {
    let src = r#"
        ese single_number(nums) {
            ayanmo acc = 0;
            fun n ninu nums {
                acc = acc ^ n;
            }
            pada acc;
        }

        ayanmo single = single_number([4, 1, 2, 1, 2]);
        ayanmo mask = ((1 << 4) | 3) & 19;
        ayanmo shifted = 64 >> 2;
    "#;
    assert_eq!(run_and_get(src, "single").unwrap(), IfaValue::Int(4));
    assert_eq!(run_and_get(src, "mask").unwrap(), IfaValue::Int(19));
    assert_eq!(run_and_get(src, "shifted").unwrap(), IfaValue::Int(16));
}

#[test]
fn test_leetcode_226_invert_binary_tree_struct() {
    let src = r#"
        struct TreeNode {
            val: Int,
            left: Any,
            right: Any,
        }

        ese invert_tree(root) {
            ti (root == nil) {
                pada nil;
            }
            ayanmo tmp = root.left;
            root.left = invert_tree(root.right);
            root.right = invert_tree(tmp);
            pada root;
        }

        ayanmo tree = TreeNode(
            4,
            TreeNode(2, TreeNode(1, nil, nil), TreeNode(3, nil, nil)),
            TreeNode(7, TreeNode(6, nil, nil), TreeNode(9, nil, nil))
        );
        ayanmo inverted = invert_tree(tree);
        ayanmo root_val = inverted.val;
        ayanmo left_val = inverted.left.val;
        ayanmo left_left_val = inverted.left.left.val;
        ayanmo right_val = inverted.right.val;
    "#;
    assert_eq!(run_and_get(src, "root_val").unwrap(), IfaValue::Int(4));
    assert_eq!(run_and_get(src, "left_val").unwrap(), IfaValue::Int(7));
    assert_eq!(run_and_get(src, "left_left_val").unwrap(), IfaValue::Int(9));
    assert_eq!(run_and_get(src, "right_val").unwrap(), IfaValue::Int(2));
}
