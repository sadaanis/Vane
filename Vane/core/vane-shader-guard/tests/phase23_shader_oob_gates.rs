//! Phase 23 Ring 3 static WGSL out-of-bounds and loop-bound shader guard tests.

use vane_shader_guard::{ShaderGuardError, ShaderSourceKind, validate_untrusted_shader};

#[test]
fn rejects_unbounded_loop_shader() {
    let wgsl = r"
@compute @workgroup_size(1)
fn main() {
    var i: u32 = 0u;
    loop {
        i = i + 1u;
        if (i == 0u) {
            break;
        }
    }
}
";
    let err = validate_untrusted_shader(wgsl, ShaderSourceKind::Wgsl)
        .expect_err("unbounded loop must be rejected statically");
    assert!(
        matches!(err, ShaderGuardError::UnboundedLoop { .. }),
        "expected UnboundedLoop, got {err:?}"
    );
}

#[test]
fn rejects_static_out_of_bounds_array_write() {
    let wgsl = r"
@compute @workgroup_size(1)
fn main() {
    var arr: array<f32, 4>;
    arr[99] = 1.0;
}
";
    let err = validate_untrusted_shader(wgsl, ShaderSourceKind::Wgsl)
        .expect_err("static OOB array write must be rejected");
    assert!(
        matches!(
            err,
            ShaderGuardError::OutOfBoundsStaticAccess { .. }
                | ShaderGuardError::NagaValidationFailed(_)
        ),
        "expected static OOB error, got {err:?}"
    );
}

#[test]
fn accepts_valid_bounded_shader_and_reports_ir_cost() {
    let wgsl = r"
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    var arr: array<f32, 4>;
    var sum: f32 = f32(gid.x);
    for (var i: u32 = 0u; i < 4u; i = i + 1u) {
        arr[i] = sum * 0.25;
        sum = sum + arr[i];
    }
}
";
    let report = validate_untrusted_shader(wgsl, ShaderSourceKind::Wgsl)
        .expect("bounded in-bounds shader must pass");
    assert!(report.weighted_ir_ops > 0);
    assert_eq!(report.max_loop_iterations, 4);
}
