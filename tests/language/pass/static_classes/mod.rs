use crate::support::{Case, Inputs, stderr};
use std::fs;

fn execute(case: &Case, expected: &str) {
    let output = case.build_and_run(false);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

macro_rules! statics {
    ($name:ident, $source:literal, $expected:expr) => {
        #[test]
        fn $name() {
            let n = Inputs::new(stringify!($name)).next(2, 20);
            execute(
                &Case::new(&$source.replace("$n", &n.to_string())),
                &format!("{}\n", $expected(n)),
            );
        }
    };
}

statics!(
    reads_initialized_static_field,
    "static class Manager:\n\tvar money: int = $n\nfunc main() -> void:\n\tprintln(Manager.money)\n",
    |n| n
);
statics!(
    assigns_field_without_constructing_an_instance,
    "static class Manager:\n\tvar money: int = 0\nfunc main() -> void:\n\tManager.money = $n\n\tprintln(Manager.money)\n",
    |n| n
);
statics!(
    assigns_through_a_static_method_and_reads_elsewhere,
    "static class Manager:\n\tvar money: int = 1\n\tfunc set(x: int) -> void:\n\t\tManager.money = x\nfunc main() -> void:\n\tManager.set($n)\n\tprintln(Manager.money)\n",
    |n| n
);
statics!(
    uses_static_method_on_an_instantiable_class,
    "class Manager:\n\tvar money: int = 1\n\tstatic func rate(x: int) -> int:\n\t\treturn x * 2\nfunc main() -> void:\n\tauto local = Manager.new()\n\tprintln(Manager.rate($n) + local.money)\n",
    |n| n * 2 + 1
);
statics!(
    static_members_respect_private_sections,
    "static class Manager:\n\tprivate:\n\tvar money: int = $n\n\tfunc internal() -> int:\n\t\treturn Manager.money\n\tpublic:\n\tfunc show() -> int:\n\t\treturn Manager.internal()\nfunc main() -> void:\n\tprintln(Manager.show())\n",
    |n| n
);
statics!(
    static_compound_assignment_remains_checked,
    "static class Manager:\n\tvar money: int = $n\nfunc main() -> void:\n\tManager.money *= 2\n\tManager.money -= 1\n\tprintln(Manager.money)\n",
    |n| n * 2 - 1
);
statics!(
    initializes_static_fields_in_dependency_order,
    "static class Manager:\n\tvar total: int = Manager.base + 2\n\tvar base: int = $n\nfunc main() -> void:\n\tprintln(Manager.total)\n",
    |n| n + 2
);
statics!(
    workers_observe_the_same_initialized_storage,
    "import std.thread\nstatic class Manager:\n\tvar money: int = 0\n\tfunc update(n: int) -> void:\n\t\tManager.money = n\nfunc main() -> void:\n\tauto worker = thread.spawn(Manager.update, $n)\n\tthread.join(worker)\n\tprintln(Manager.money)\n",
    |n| n
);
statics!(
    reads_and_writes_boolean_fields,
    "static class Manager:\n\tvar enabled: bool = false\nfunc main() -> void:\n\tManager.enabled = $n > 0\n\tprintln(Manager.enabled)\n",
    |_| true
);

#[test]
fn qualified_import_and_using_refer_to_the_same_static_storage() {
    let n = Inputs::new("qualified_import_and_using_refer_to_the_same_static_storage").next(2, 20);
    let case = Case::new(&format!(
        "import state\nusing state.Manager\nfunc main() -> void:\n\tManager.money = {n}\n\tprintln(state.Manager.money)\n"
    ));
    fs::write(
        case.path("state.cdt"),
        "export static class Manager:\n\tvar money: int = 1\n",
    )
    .unwrap();
    execute(&case, &format!("{n}\n"));
}

#[test]
fn direct_class_import_exposes_qualified_static_members() {
    let n = Inputs::new("direct_class_import_exposes_qualified_static_members").next(2, 20);
    let case = Case::new(&format!(
        "import state.Manager as Alias\nfunc main() -> void:\n\tAlias.set({n})\n\tprintln(Alias.money)\n"
    ));
    fs::write(case.path("state.cdt"), "export static class Manager:\n\tvar money: int = 1\n\tfunc set(x: int) -> void:\n\t\tManager.money = x\n").unwrap();
    execute(&case, &format!("{n}\n"));
}
