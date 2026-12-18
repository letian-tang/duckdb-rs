//! Check the generated CMake source, not the original DuckDB checkout.
#![cfg(feature = "bundled-cmake")]

#[test]
fn select_hook_is_optional_and_precedes_alias_registration() {
    let overlay = std::path::Path::new(env!("OUT_DIR")).join("duckdb-2.0.1-select/src");
    let header = std::fs::read_to_string(overlay.join("include/duckdb/planner/planner_extension.hpp")).unwrap();
    assert!(header.contains("(*select_bind_function)(PlannerExtensionInput &, SelectNode &) = nullptr"));
    let binder = std::fs::read_to_string(overlay.join("planner/binder/query_node/bind_select_node.cpp")).unwrap();
    let expand = binder.find("ExpandStarExpressions(statement.select_list").unwrap();
    let guard = binder.find("if (extension.select_bind_function)").unwrap();
    let call = "extension.select_bind_function(input, statement);";
    assert_eq!(binder.matches(call).count(), 1);
    let hook = binder.find(call).unwrap();
    let aliases = binder.find("bind_state.alias_map[").unwrap();
    assert!(expand < guard && guard < hook && hook < aliases);
}
