use crate::support::{Case, Inputs, stderr};
use std::fs;

macro_rules! example {
    ($name:ident, $source:literal, $expected:literal) => {
        #[test]
        fn $name() {
            let input = Inputs::new(stringify!($name));
            check(input, $source, $expected);
        }
    };
}

fn check(mut input: Inputs, source: &str, expected: &str) {
    let n = input.next(5, 37);
    let source = source
        .replace("$n", &n.to_string())
        .replace("$two", &(n * 2).to_string());
    let expected = expected
        .replace("$n", &n.to_string())
        .replace("$one", &(n + 1).to_string())
        .replace("$plus", &(n + 2).to_string())
        .replace("$two", &(n * 2).to_string());
    input.expect(&source, true, &expected, 0);
}

#[test]
fn imports_exported_classes_by_qualified_and_using_names() {
    let n = Inputs::new("class_import").next(5, 37);
    let case = Case::new(
        "import model\nusing model.Score\nfunc main() -> void:\n\tvar first: model.Score = model.Score.new()\n\tvar second: Score = Score.new()\n\tprintln(first.value + second.value)\n",
    );
    fs::write(
        case.path("model.cdt"),
        format!("export class Score:\n\tvar value: int = {n}\n"),
    )
    .unwrap();
    let result = case.build_and_run(false);
    assert!(result.status.success(), "{}", stderr(&result));
    assert_eq!(result.stdout, format!("{}\n", n * 2).as_bytes());
}
example!(
    default_value_class,
    "class Gauge:\n\tvar reading: int = $n\nauto gauge = Gauge.new()\nprintln(gauge.reading)\n",
    "$n\n"
);
example!(
    explicit_assignment,
    "class Gauge:\n\tvar reading: int = 0\nauto gauge = Gauge.new()\ngauge.reading = $n\nprintln(gauge.reading)\n",
    "$n\n"
);
example!(
    constructor_stores_owned_string,
    "class Label:\n\tvar text: String\n\tfunc _init(message: String) -> void:\n\t\ttext = message\nvar owned: String = \"$n\"\nauto label = Label.new(owned)\nprintln(label.text)\n",
    "$n\n"
);
example!(
    named_and_default_constructor_arguments,
    "class Pair:\n\tvar left: int\n\tvar right: int\n\tfunc _init(a: int, b: int = 2) -> void:\n\t\tleft = a\n\t\tright = b\nauto pair = Pair.new(a: $n)\nprintln(pair.left)\nprintln(pair.right)\n",
    "$n\n2\n"
);
example!(
    constructor_definite_initialization,
    "class Choice:\n\tvar value: int\n\tfunc _init(n: int, first: bool) -> void:\n\t\tif first:\n\t\t\tvalue = n\n\t\t\treturn\n\t\telse:\n\t\t\tvalue = -n\nprintln(Choice.new($n, true).value)\nprintln(Choice.new($n, false).value)\n",
    "$n\n-$n\n"
);
example!(
    constructor_early_error,
    "class Item:\n\tvar name: String\n\tvar quantity: int\n\tfunc _init(n: int) -> void:\n\t\tname = String(\"temporary\")\n\t\tif n > 0:\n\t\t\tthrow n\n\t\tquantity = 0\ntry:\n\tauto failed = Item.new($n)\n\tprintln(failed.quantity)\ncatch value: int:\n\tprintln(value)\n",
    "$n\n"
);
example!(
    class_parameter_modes,
    "class Gauge:\n\tvar reading: int = $n\nfunc inspect(gauge: Gauge) -> int:\n\treturn gauge.reading\nfunc reset(gauge: Gauge) -> void:\n\tgauge.reading = 0\nauto gauge = Gauge.new()\nprintln(inspect(gauge))\nreset(gauge)\nprintln(inspect(gauge))\n",
    "$n\n0\n"
);
example!(
    class_value_can_move,
    "class Gauge:\n\tvar reading: int = $n\nfunc transfer(value: Gauge) -> Gauge:\n\treturn value\nauto start = Gauge.new()\nauto end = transfer(start)\nprintln(end.reading)\n",
    "$n\n"
);
example!(
    constructor_preserves_completed_base_on_success,
    "class Base:\n\tvar value: int\n\tfunc _init(number: int) -> void:\n\t\tvalue = number\nclass Child extends Base:\n\tvar other: int = 2\n\tfunc _init(n: int) -> void:\n\t\tsuper._init(n)\n\t\tother = value + other\nauto child = Child.new($n)\nprintln(child.value)\nprintln(child.other)\n",
    "$n\n$plus\n"
);
example!(
    inherited_method_uses_private_base_state,
    "class Base:\n\tprivate:\n\tvar value: int = $n\n\tpublic:\n\tfunc read_value() -> int:\n\t\treturn value\nclass Child extends Base:\n\tvar flag: bool = true\nprintln(Child.new().read_value())\n",
    "$n\n"
);
example!(
    override_can_call_super,
    "class Base:\n\tvar value: int = $n\n\tfunc measure() -> int:\n\t\treturn value\nclass Child extends Base:\n\tvar extra: int = 2\n\toverride func measure() -> int:\n\t\treturn super.measure() + extra\nprintln(Child.new().measure())\n",
    "$plus\n"
);
example!(
    local_names_shadow_fields,
    "class Index:\n\tvar count: int = $n\n\tfunc compare(count: int) -> int:\n\t\tprintln(count)\n\t\treturn self.count\nprintln(Index.new().compare(2))\n",
    "2\n$n\n"
);
example!(
    property_accessors_use_backing_slot,
    "class Bounded:\n\tvar value: int = 0:\n\t\tget:\n\t\t\treturn value\n\t\tset(next):\n\t\t\tvalue = next if next >= 0 else 0\nauto x = Bounded.new()\nx.value = $n\nprintln(x.value)\nx.value = -$n\nprintln(x.value)\n",
    "$n\n0\n"
);
example!(
    compound_property_reads_and_writes_once,
    "class Counters:\n\tvar number: int = 1:\n\t\tget:\n\t\t\tprintln(\"get\")\n\t\t\treturn number\n\t\tset(value):\n\t\t\tprintln(\"set\")\n\t\t\tnumber = value\nauto c = Counters.new()\nc.number += $n\nprintln(c.number)\n",
    "get\nset\nget\n$one\n"
);
example!(
    computed_property_has_no_backing_slot,
    "class Counter:\n\tprivate:\n\tvar items: int = 0\n\tpublic:\n\tvar doubled: int:\n\t\tget:\n\t\t\treturn items * 2\n\t\tset(value):\n\t\t\titems = value / 2\nauto c = Counter.new()\nc.doubled = $two\nprintln(c.doubled)\n",
    "$two\n"
);
example!(
    inline_linked_property,
    "class Linked:\n\tvar state: int = 0: get = fetch, set = store\n\tfunc fetch() -> int:\n\t\treturn state\n\tfunc store(value: int) -> void:\n\t\tstate = value\nauto item = Linked.new()\nitem.state = $n\nprintln(item.state)\n",
    "$n\n"
);
example!(
    indented_linked_property,
    "class Linked:\n\tvar state: int = $n:\n\t\tget = fetch\n\tfunc fetch() -> int:\n\t\treturn state + 2\nprintln(Linked.new().state)\n",
    "$plus\n"
);
example!(
    nullable_reference_refines_and,
    "class Target:\n\tvar number: int = $n\nauto target = Target.new()\nvar view: Ref[Target]? = target\nif view != null and view.number > 0:\n\tprintln(view.number)\nview = null\nif view == null:\n\tprintln(\"empty\")\n",
    "$n\nempty\n"
);
example!(
    nullable_reference_matches_null_and_presence,
    "class Target:\n\tvar number: int = $n\nauto target = Target.new()\nvar view: Ref[Target]? = target\nmatch view:\n\tcase reference: Ref[Target]:\n\t\tprintln(reference.number)\n\tcase null:\n\t\tprintln(\"empty\")\n",
    "$n\n"
);
example!(
    class_reference_lives_until_last_use,
    "class Cell:\n\tvar value: int = $n\nauto cell = Cell.new()\nvar pointer: Ref[Cell] = cell\nprintln(pointer.value)\ncell.value = 2\nprintln(cell.value)\n",
    "$n\n2\n"
);
example!(
    abstract_and_dynamic_dispatch,
    "abstract class Signal:\n\tabstract func level() -> int\n\tfunc offset() -> int:\n\t\treturn level() + 2\nclass High extends Signal:\n\toverride func level() -> int:\n\t\treturn $n\nclass Low extends Signal:\n\toverride func level() -> int:\n\t\treturn 0\nauto high = High.new()\nauto low = Low.new()\nvar signal: Ref[Dyn[Signal]]? = high\nif signal != null:\n\tprintln(signal.offset())\nsignal = low\nif signal != null:\n\tprintln(signal.offset())\n",
    "$plus\n2\n"
);
example!(
    static_reference_identity,
    "class Cell:\n\tvar value: int = $n\nauto a = Cell.new()\nauto b = Cell.new()\nvar first: Ref[Cell] = a\nvar alias: Ref[Cell] = a\nvar second: Ref[Cell] = b\nprintln(same_ref(first, alias))\nprintln(same_ref(first, second))\n",
    "true\nfalse\n"
);
example!(
    dynamic_reference_identity,
    "abstract class Base:\n\tabstract func value() -> int\nclass Item extends Base:\n\toverride func value() -> int:\n\t\treturn $n\nauto a = Item.new()\nauto b = Item.new()\nvar first: Ref[Dyn[Base]]? = a\nvar second: Ref[Dyn[Base]]? = b\nprintln(same_ref(first, second))\nfirst = null\nsecond = null\nprintln(same_ref(first, second))\n",
    "false\ntrue\n"
);
example!(
    class_equality_is_explicit,
    "class Card:\n\tvar score: int = $n\n\tfunc equals(other: Card) -> bool:\n\t\treturn score == other.score\nauto a = Card.new()\nauto b = Card.new()\nprintln(a == b)\nb.score += 2\nprintln(a != b)\n",
    "true\ntrue\n"
);
example!(
    classes_inside_classes,
    "class Inner:\n\tvar number: int = $n\nclass Outer:\n\tvar value: Inner = Inner.new()\nauto outer = Outer.new()\nouter.value.number += 2\nprintln(outer.value.number)\n",
    "$plus\n"
);
example!(
    class_constructor_preserves_base_errors,
    "class Base:\n\tvar value: int\n\tfunc _init(n: int) -> void:\n\t\tif n > 0:\n\t\t\tthrow n\n\t\tvalue = n\nclass Child extends Base:\n\tvar second: int = 0\n\tfunc _init(n: int) -> void:\n\t\tsuper._init(n)\ntry:\n\tauto c = Child.new($n)\n\tprintln(c.second)\ncatch caught: int:\n\tprintln(caught)\n",
    "$n\n"
);
example!(
    class_reference_can_return_a_parameter_borrow,
    "class Cell:\n\tvar content: int = $n\nfunc borrow(cell: Cell) -> Ref[Cell]:\n\tvar view: Ref[Cell] = cell\n\treturn view\nauto value = Cell.new()\nauto view = borrow(value)\nprintln(view.content)\n",
    "$n\n"
);
