use crate::support::{Case, Inputs, stderr};

fn rejects(source: &str, message: &str) {
    let n = Inputs::new(message).next(5, 37);
    let case = Case::new(&source.replace("$n", &n.to_string()));
    let output = case.cdt(&["--script", "-R", "-o", "invalid-rust", "program.cdt"]);
    assert!(!output.status.success(), "{source}");
    assert!(!case.path("invalid-rust").exists());
    assert!(
        stderr(&output).contains(message),
        "{source}\n{}",
        stderr(&output)
    );
}

#[test]
fn rejects_partial_construction_and_escape() {
    rejects(
        "class Item:\n\tvar data: String\n\tfunc _init(flag: bool) -> void:\n\t\tif flag:\n\t\t\tdata = String(\"$n\")\nauto item = Item.new(false)\n",
        "field is not initialized",
    );
    rejects(
        "class Item:\n\tvar data: int = $n\n\tfunc _init() -> void:\n\t\tauto escaped = self\n",
        "incomplete receiver cannot escape",
    );
    rejects(
        "class Base:\n\tvar data: int = $n\nclass Item extends Base:\n\tfunc _init() -> void:\n\t\tprintln(data)\n\t\tsuper._init()\n",
        "super._init must be the first",
    );
}

#[test]
fn rejects_illegal_inheritance_and_override_contracts() {
    rejects(
        "class A extends B:\n\tvar own: int = $n\nclass B extends A:\n\tvar other: int = 0\n",
        "cyclic class inheritance",
    );
    rejects(
        "abstract class A:\n\tabstract func value() -> int\nclass B extends A:\n\tvar value2: int = $n\n",
        "concrete class must implement",
    );
    rejects(
        "abstract class A:\n\tvar owned: int = $n\nauto value = A.new()\n",
        "abstract class cannot be constructed",
    );
    rejects(
        "class A:\n\tfunc value() -> int:\n\t\treturn $n\nclass B extends A:\n\tfunc value() -> int:\n\t\treturn 0\n",
        "override must preserve",
    );
    rejects(
        "class A:\n\tfunc value() -> int:\n\t\treturn $n\nclass B extends A:\n\toverride func value() -> int:\n\t\tthrow $n\n",
        "override exceeds",
    );
    rejects(
        "class A:\n\tvar state: int = $n\n\tfunc update() -> void:\n\t\tprintln(state)\nclass B extends A:\n\toverride func update() -> void:\n\t\tstate += 1\n",
        "override exceeds",
    );
}

#[test]
fn rejects_private_access_and_unbacked_properties() {
    rejects(
        "class Closed:\n\tprivate:\n\tvar secret: int = $n\nauto obj = Closed.new()\nprintln(obj.secret)\n",
        "is private",
    );
    rejects(
        "class Closed:\n\tprivate:\n\tfunc secret() -> int:\n\t\treturn $n\nauto obj = Closed.new()\nprintln(obj.secret())\n",
        "is private",
    );
    rejects("class Empty:\n\tpublic:\n", "access label needs");
    rejects(
        "class Number:\n\tvar number: int:\n\t\tget:\n\t\t\treturn number\n\t\tset(value):\n\t\t\tprintln(value)\n",
        "computed property has no backing field",
    );
}

#[test]
fn rejects_unchecked_references_and_borrow_conflicts() {
    rejects(
        "class Item:\n\tvar value: int = $n\nvar missing: Ref[Item]? = null\nprintln(missing.value)\n",
        "check this nullable",
    );
    rejects(
        "class Item:\n\tvar value: int = $n\nauto item = Item.new()\nvar view: Ref[Item] = item\nitem.value = 0\nprintln(view.value)\n",
        "access conflicts with a live view",
    );
    rejects(
        "class Item:\n\tvar value: int = $n\nfunc dangling() -> Ref[Item]:\n\tauto item = Item.new()\n\tvar view: Ref[Item] = item\n\treturn view\n",
        "cannot outlive its local owner",
    );
    rejects(
        "class Item:\n\tvar value: int = $n\nauto item = Item.new()\nvar pointer: Ref[Item]? = item\nif pointer != null:\n\tpointer = null\n\tprintln(pointer.value)\n",
        "check this nullable",
    );
}
