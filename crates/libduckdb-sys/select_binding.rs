//! Build a private source overlay. Never edit the checkout or Cargo's git cache.
use std::{fs, path::Path};

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let e = entry.unwrap();
        let name = e.file_name();
        if name == ".git" {
            continue;
        }
        let target = dst.join(&name);
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &target);
        } else if e.file_type().unwrap().is_file() {
            if !target.is_file() || fs::read(e.path()).unwrap() != fs::read(&target).unwrap() {
                fs::copy(e.path(), target).unwrap();
            }
        }
    }
}

fn insert(root: &Path, path: &str, anchor: &str, code: &str) {
    let path = root.join(path);
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(
        text.matches(anchor).count(),
        1,
        "review DuckDB overlay for {}",
        path.display()
    );
    fs::write(path, text.replace(anchor, &format!("{code}{anchor}"))).unwrap();
}

pub fn prepare(src: &Path, dst: &Path) -> String {
    assert_eq!(
        env!("CARGO_PKG_VERSION"),
        "1.20001.0",
        "review DuckDB 2.0.1 SELECT hook"
    );
    // The overlay has no .git and otherwise inherits the consuming project's HEAD.
    let rev = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(src)
        .output()
        .unwrap();
    assert!(rev.status.success(), "cannot identify DuckDB source checkout");
    let hash = String::from_utf8(rev.stdout).unwrap().trim().to_owned();
    assert_eq!(
        hash, "8d78114e90a53823803660bf821f6073ac87da8c",
        "review SELECT hook against new DuckDB source"
    );
    copy_tree(src, dst);
    let header = "src/include/duckdb/planner/planner_extension.hpp";
    let binder = "src/planner/binder/query_node/bind_select_node.cpp";
    insert(
        dst,
        header,
        "class PlannerExtension {",
        "class SelectNode;\n#define DUCKDB_NEO_SELECT_BIND_HOOK 1\n",
    );
    insert(
        dst,
        header,
        "\t//! Additional planner info",
        "\t//! After FROM and star expansion, before SELECT alias registration.\n\tvoid (*select_bind_function)(PlannerExtensionInput &, SelectNode &) = nullptr;\n\n",
    );
    insert(
        dst,
        binder,
        "namespace duckdb {",
        "#include \"duckdb/planner/planner_extension.hpp\"\n\n",
    );
    insert(
        dst,
        binder,
        "\tauto &bind_state = result.bind_state;",
        r#"	for (auto &extension : PlannerExtension::Iterate(context)) {
		if (extension.select_bind_function) {
			PlannerExtensionInput input {context, *this, extension.planner_info.get()};
			extension.select_bind_function(input, statement);
		}
	}
"#,
    );
    // COALESCE only evaluates later arguments for rows still NULL. Match
    // CASE's CSE boundary while leaving TRY's separate error scope intact.
    let cse = dst.join("src/optimizer/cse_optimizer.cpp");
    let text = fs::read_to_string(&cse).unwrap();
    let visit = "\t\tExpressionIterator::EnumerateChildren(expr, [&](Expression &child) { CountExpressions(child, state); });\n\t\tstate.inside_try = save_inside_try;";
    assert_eq!(text.matches(visit).count(), 1, "review COALESCE CSE guard");
    let guarded = r#"		const auto save_short_circuit = state.short_circuited;
		const bool coalesce = expr.GetExpressionType() == ExpressionType::OPERATOR_COALESCE;
		ExpressionIterator::EnumerateChildren(expr, [&](Expression &child) {
			CountExpressions(child, state);
			if (coalesce) {
				state.short_circuited = true;
			}
		});
		state.short_circuited = save_short_circuit;
		state.inside_try = save_inside_try;"#;
    fs::write(cse, text.replace(visit, guarded)).unwrap();
    // Resolve the empty conjunction only after both inputs have been bound.
    // Keep the parsed NATURAL join free of an unserializable ON clause.
    insert(
        dst,
        header,
        "\t//! Additional planner info",
        "#define DUCKDB_NEO_EMPTY_NATURAL_JOIN 1\n\tbool allow_empty_natural_join = false;\n\n",
    );
    let join = "src/planner/binder/tableref/bind_joinref.cpp";
    insert(
        dst,
        join,
        "namespace duckdb {",
        "#include \"duckdb/planner/planner_extension.hpp\"\n\n",
    );
    insert(
        dst,
        join,
        "\t\tif (extra_using_columns.empty()) {",
        r#"		if (extra_using_columns.empty()) {
			for (auto &extension : PlannerExtension::Iterate(context)) {
				if (extension.allow_empty_natural_join) {
					ref.condition = ConstantExpression::Boolean(true);
					break;
				}
			}
		}
"#,
    );
    // The dialect controls only the traversal of unqualified star candidates.
    // Native binding, USING deduplication, replacements and tbl.* remain native.
    insert(
        dst,
        header,
        "class SelectNode;",
        "class BindContext;\nclass JoinRef;\nclass Identifier;\n",
    );
    insert(
        dst,
        header,
        "\t//! Additional planner info",
        "#define DUCKDB_NEO_JOIN_STAR_ORDER 1\n\tvoid (*join_star_order)(BindContext &, BindContext &, BindContext &, const JoinRef &, const vector<Identifier> &) = nullptr;\n\n",
    );
    insert(
        dst,
        "src/include/duckdb/planner/bind_context.hpp",
        "\texplicit BindContext(Binder &binder);",
        "\t//! Optional traversal order of (binding index, column index) for bare *.\n\tvector<pair<idx_t, idx_t>> star_order;\n",
    );
    insert(
        dst,
        join,
        "\tbind_context.AddContext(std::move(left_binder.bind_context));",
        r#"	for (auto &extension : PlannerExtension::Iterate(context)) {
		if (extension.join_star_order) {
			extension.join_star_order(bind_context, left_binder.bind_context, right_binder.bind_context, ref, extra_using_columns);
		}
	}
"#,
    );
    let context = dst.join("src/planner/bind_context.cpp");
    let text = fs::read_to_string(&context).unwrap();
    let head = "\t\treference_set_t<UsingColumnSet> handled_using_columns;\n";
    let tail = "\t} else {\n\t\t// SELECT tbl.* case";
    let (before, body) = text.split_once(head).unwrap();
    let (body, after) = body.split_once(tail).unwrap();
    let visit = body
        .split_once("for (auto &column_name : column_names) {\n")
        .unwrap()
        .1
        .strip_suffix("\t\t\t}\n\t\t}\n")
        .unwrap();
    assert_eq!(visit.matches("continue;").count(), 3, "review star visitor");
    let visit = visit.replace("continue;", "return;");
    let expansion = r#"		auto emit_column = [&](Binding &binding, const Identifier &column_name) {
			auto &binding_alias = binding.GetBindingAlias();
$VISIT		};
		if (star_order.empty()) {
			for (auto &entry : bindings_list) {
				for (auto &column_name : entry->GetColumnNames()) {
					emit_column(*entry, column_name);
				}
			}
		} else {
			for (const auto &column : star_order) {
				auto &binding = *bindings_list.at(column.first);
				emit_column(binding, binding.GetColumnNames().at(column.second));
			}
		}
"#
    .replace("$VISIT", &visit);
    fs::write(context, format!("{before}{head}{expansion}{tail}{after}")).unwrap();
    let join = dst.join(join);
    let text = fs::read_to_string(&join).unwrap();
    let guard = "if (extra_using_columns.empty()) {\n\t\t\t// no matching bindings";
    assert_eq!(text.matches(guard).count(), 1, "review NATURAL join guard");
    fs::write(
        join,
        text.replace(
            guard,
            "if (extra_using_columns.empty() && !ref.condition) {\n\t\t\t// no matching bindings",
        ),
    )
    .unwrap();
    hash
}
