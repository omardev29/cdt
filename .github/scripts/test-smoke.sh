#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
export CDT_TEST_SEED=${CDT_TEST_SEED:-42}
cargo test --frozen --bin cdt
cargo test --frozen --test cli -- --exact reports_tool_version_and_usage_errors
cargo test --frozen --test language -- --exact \
    pass::accepts_static_hello_world_in_script_mode \
    pass::ownership::splits_and_writes_two_disjoint_regions \
    pass::ranges::slices_forward_and_backward_as_lazy_ranges \
    pass::collections::accepts_explicit_type_arguments \
    pass::library::interpolates_nested_strings_and_literal_braces \
    pass::classes::abstract_and_dynamic_dispatch
