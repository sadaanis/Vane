//! Static out-of-bounds access detection and loop-weighted IR instruction-cost gating on
//! validated `naga 30.0.2` modules (Ring 3 shader defense).

use naga::valid::{FunctionInfo, ModuleInfo};
use naga::{ArraySize, Expression, Function, Handle, Module, Statement, TypeInner};

use crate::ShaderGuardError;
use crate::loop_bounds::FunctionLoopReport;

/// Hard ceiling on loop-weighted static Naga IR operations per shader module.
pub const MAX_WEIGHTED_IR_OPS: u32 = 16_384;

/// Verifies every statically indexed array/vector/matrix access is strictly within bounds and
/// that the loop-weighted IR operation count stays within [`MAX_WEIGHTED_IR_OPS`].
///
/// Returns the computed worst-case weighted IR operation count for telemetry.
///
/// # Errors
/// Returns [`ShaderGuardError::OutOfBoundsStaticAccess`] or
/// [`ShaderGuardError::InstructionBudgetExceeded`].
pub fn check_static_bounds_and_cost(
    module: &Module,
    module_info: &ModuleInfo,
    helper_reports: &[FunctionLoopReport],
    entry_reports: &[FunctionLoopReport],
) -> Result<u32, ShaderGuardError> {
    let mut total_weighted_ops = 0u32;

    for (idx, (handle, func)) in module.functions.iter().enumerate() {
        let name = func.name.as_deref().unwrap_or("<helper>");
        check_function_static_bounds(module, func, &module_info[handle], name)?;
        let loop_mult = helper_reports
            .get(idx)
            .map_or(1, |r| r.max_loop_iterations.max(1));
        let ops = estimate_function_weighted_ops(func, loop_mult);
        total_weighted_ops = total_weighted_ops.saturating_add(ops);
        if total_weighted_ops > MAX_WEIGHTED_IR_OPS {
            return Err(ShaderGuardError::InstructionBudgetExceeded {
                function: name.to_owned(),
                ops: total_weighted_ops,
                max_ops: MAX_WEIGHTED_IR_OPS,
            });
        }
    }

    for (idx, ep) in module.entry_points.iter().enumerate() {
        check_function_static_bounds(
            module,
            &ep.function,
            module_info.get_entry_point(idx),
            &ep.name,
        )?;
        let loop_mult = entry_reports
            .get(idx)
            .map_or(1, |r| r.max_loop_iterations.max(1));
        let ops = estimate_function_weighted_ops(&ep.function, loop_mult);
        total_weighted_ops = total_weighted_ops.saturating_add(ops);
        if total_weighted_ops > MAX_WEIGHTED_IR_OPS {
            return Err(ShaderGuardError::InstructionBudgetExceeded {
                function: ep.name.clone(),
                ops: total_weighted_ops,
                max_ops: MAX_WEIGHTED_IR_OPS,
            });
        }
    }

    Ok(total_weighted_ops)
}

fn check_function_static_bounds(
    module: &Module,
    func: &Function,
    fn_info: &FunctionInfo,
    func_name: &str,
) -> Result<(), ShaderGuardError> {
    for (_expr_handle, expr) in func.expressions.iter() {
        match *expr {
            Expression::AccessIndex { base, index } => {
                let base_inner = fn_info[base].ty.inner_with(&module.types);
                if let Some(len) = static_indexable_length(module, base_inner)
                    && index >= len
                {
                    return Err(ShaderGuardError::OutOfBoundsStaticAccess {
                        function: func_name.to_owned(),
                        index,
                        length: len,
                    });
                }
            }
            Expression::Access { base, index } => {
                let base_inner = fn_info[base].ty.inner_with(&module.types);
                if let Some(len) = static_indexable_length(module, base_inner)
                    && let Some(const_idx) = resolve_const_index(module, func, index)
                {
                    match const_idx {
                        Ok(u) if u >= len => {
                            return Err(ShaderGuardError::OutOfBoundsStaticAccess {
                                function: func_name.to_owned(),
                                index: u,
                                length: len,
                            });
                        }
                        Err(neg_marker) => {
                            return Err(ShaderGuardError::OutOfBoundsStaticAccess {
                                function: func_name.to_owned(),
                                index: neg_marker,
                                length: len,
                            });
                        }
                        Ok(_) => {}
                    }
                }
            }
            _ => {}
        }
    }

    Ok(())
}

fn static_indexable_length(module: &Module, inner: &TypeInner) -> Option<u32> {
    match inner {
        TypeInner::Array {
            size: ArraySize::Constant(n),
            ..
        }
        | TypeInner::BindingArray {
            size: ArraySize::Constant(n),
            ..
        } => Some(n.get()),
        TypeInner::Vector { size, .. } => Some(*size as u32),
        TypeInner::Matrix { columns, .. } => Some(*columns as u32),
        TypeInner::Pointer { base, .. } => {
            static_indexable_length(module, &module.types[*base].inner)
        }
        TypeInner::ValuePointer { size: Some(sz), .. } => Some(*sz as u32),
        _ => None,
    }
}

fn resolve_const_index(
    module: &Module,
    func: &Function,
    expr: Handle<Expression>,
) -> Option<Result<u32, u32>> {
    match &func.expressions[expr] {
        Expression::Literal(naga::Literal::U32(v)) => Some(Ok(*v)),
        Expression::Literal(naga::Literal::I32(v)) => {
            if *v < 0 {
                Some(Err(u32::MAX))
            } else {
                Some(Ok(u32::try_from(*v).unwrap_or(u32::MAX)))
            }
        }
        Expression::Literal(naga::Literal::AbstractInt(v)) => {
            if *v < 0 {
                Some(Err(u32::MAX))
            } else {
                Some(Ok(u32::try_from(*v).unwrap_or(u32::MAX)))
            }
        }
        Expression::Constant(c_handle) => {
            let constant = &module.constants[*c_handle];
            match &module.global_expressions[constant.init] {
                Expression::Literal(naga::Literal::U32(v)) => Some(Ok(*v)),
                Expression::Literal(naga::Literal::I32(v)) => {
                    if *v < 0 {
                        Some(Err(u32::MAX))
                    } else {
                        Some(Ok(u32::try_from(*v).unwrap_or(u32::MAX)))
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn estimate_function_weighted_ops(func: &Function, max_loop_mult: u32) -> u32 {
    let base_ops = u32::try_from(func.expressions.len()).unwrap_or(u32::MAX);
    let body_ops = count_block_ops(&func.body, max_loop_mult);
    base_ops.saturating_add(body_ops)
}

fn count_block_ops(block: &naga::Block, loop_mult: u32) -> u32 {
    let mut ops = 0u32;
    for stmt in block {
        ops = ops.saturating_add(match stmt {
            Statement::Loop {
                body, continuing, ..
            } => {
                let inner = count_block_ops(body, 1).saturating_add(count_block_ops(continuing, 1));
                inner.saturating_mul(loop_mult.max(1))
            }
            Statement::If { accept, reject, .. } => count_block_ops(accept, loop_mult)
                .saturating_add(count_block_ops(reject, loop_mult)),
            Statement::Switch { cases, .. } => cases.iter().fold(0u32, |acc, c| {
                acc.saturating_add(count_block_ops(&c.body, loop_mult))
            }),
            Statement::Block(b) => count_block_ops(b, loop_mult),
            _ => 1,
        });
    }
    ops
}
