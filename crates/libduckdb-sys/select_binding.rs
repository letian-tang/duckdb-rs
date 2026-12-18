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
        "review SELECT hook for {}",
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
    hash
}
