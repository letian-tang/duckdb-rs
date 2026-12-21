//! Check the generated CMake source, not the original DuckDB checkout.
#![cfg(feature = "bundled-cmake")]

#[test]
fn empty_natural_join_is_opt_in() {
    let overlay = std::path::Path::new(env!("OUT_DIR")).join("duckdb-2.0.1-select/src");
    let binder = std::fs::read_to_string(overlay.join("planner/binder/tableref/bind_joinref.cpp")).unwrap();
    let header = std::fs::read_to_string(overlay.join("include/duckdb/planner/planner_extension.hpp")).unwrap();
    assert!(header.contains("bool allow_empty_natural_join = false;"));
    let opt_in = binder.find("if (extension.allow_empty_natural_join)").unwrap();
    let guard = binder
        .find("if (extra_using_columns.empty() && !ref.condition)")
        .unwrap();
    let error = binder.find("No columns found to join on in NATURAL JOIN").unwrap();
    let bind = binder
        .find("result->condition = condition_binder.Bind(ref.condition)")
        .unwrap();
    let combine = binder.find("for (auto &condition : extra_conditions)").unwrap();
    assert!(opt_in < guard && guard < error && error < bind && bind < combine);
}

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

#[test]
fn coalesce_guards_only_later_children_and_restores_the_outer_scope() {
    let overlay = std::path::Path::new(env!("OUT_DIR")).join("duckdb-2.0.1-select/src");
    let cse = std::fs::read_to_string(overlay.join("optimizer/cse_optimizer.cpp")).unwrap();
    let operator = cse.split_once("case ExpressionClass::BOUND_OPERATOR:").unwrap().1;
    let try_guard = operator.find("state.inside_try = true;").unwrap();
    let save = operator
        .find("const auto save_short_circuit = state.short_circuited;")
        .unwrap();
    let coalesce = operator.find("ExpressionType::OPERATOR_COALESCE").unwrap();
    let visit = operator.find("CountExpressions(child, state);").unwrap();
    let guard = operator.find("if (coalesce)").unwrap();
    let skip = operator.find("state.short_circuited = true;").unwrap();
    let restore = operator.find("state.short_circuited = save_short_circuit;").unwrap();
    let restore_try = operator.find("state.inside_try = save_inside_try;").unwrap();
    assert!(try_guard < save && save < coalesce && coalesce < visit);
    assert!(visit < guard && guard < skip && skip < restore && restore < restore_try);
}

#[test]
fn join_candidate_order_preserves_native_star_resolution() {
    let overlay = std::path::Path::new(env!("OUT_DIR")).join("duckdb-2.0.1-select/src");
    let header = std::fs::read_to_string(overlay.join("include/duckdb/planner/planner_extension.hpp")).unwrap();
    assert!(
        header
            .lines()
            .any(|line| line.contains("(*join_star_order)") && line.ends_with("= nullptr;"))
    );
    let join = std::fs::read_to_string(overlay.join("planner/binder/tableref/bind_joinref.cpp")).unwrap();
    let call = join.find("extension.join_star_order(bind_context,").unwrap();
    assert!(join.find("bind_context.TransferUsingBinding(").unwrap() < call);
    assert!(call < join.find("bind_context.AddContext(").unwrap());
    let context = std::fs::read_to_string(overlay.join("planner/bind_context.cpp")).unwrap();
    let resolve = context.find("auto emit_column =").unwrap();
    let native = context.find("if (star_order.empty())").unwrap();
    assert!(context[resolve..native].contains("GetUsingBinding(column_name, binding_alias)"));
    let qualified = context.find("// SELECT tbl.* case").unwrap();
    assert_eq!(context[native..qualified].matches("emit_column(").count(), 2);
    assert!(!context[qualified..].contains("star_order"));
}
