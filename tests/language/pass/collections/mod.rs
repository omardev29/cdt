use crate::support::Inputs;

macro_rules! example {
    ($name:ident, $source:literal, $expected:literal) => {
        #[test]
        fn $name() {
            let mut input = Inputs::new(stringify!($name));
            let n = input.next(3, 80).to_string();
            input.expect(
                &$source.replace("$n", &n).replace("\\t", "\t"),
                true,
                &$expected.replace("$n", &n),
                0,
            );
        }
    };
}

example!(
    arrays_use_contextual_element_width,
    "var data: Array[u8] = [$n, 2]\nprintln(data[0]); println(len(data))\n",
    "$n\n2\n"
);
example!(
    infers_nonempty_arrays,
    "auto data = [$n, 0]\nprintln(data[0])\n",
    "$n\n"
);
example!(
    push_to_empty_array,
    "var data: Array[int] = []\ndata.push($n)\nprintln(data[0])\n",
    "$n\n"
);
example!(
    pulls_last_element_into_option,
    "var data: Array[int] = [1, $n]\nmatch data.pop():\n\tcase Some(value: int):\n\t\tprintln(value)\n\tcase None:\n\t\tprintln(0)\nprintln(len(data))\n",
    "$n\n1\n"
);
example!(
    empty_pop_produces_none,
    "var data: Array[int] = []\nprintln(data.pop() == None)\nprintln(len(data))\n",
    "true\n0\n"
);
example!(
    checked_array_access_handles_negative_indices,
    "auto data = [$n]\nmatch data.get(-1):\n\tcase Some(_):\n\t\tprintln(0)\n\tcase None:\n\t\tprintln(data[0])\n",
    "$n\n"
);
example!(
    reserve_does_not_change_logical_length,
    "auto data = [$n]\ndata.reserve(80)\nprintln(len(data)); println(data[0])\n",
    "1\n$n\n"
);
example!(
    mutates_array_elements,
    "auto data = [1, 2]\ndata[1] = $n\nprintln(data[1])\n",
    "$n\n"
);
example!(
    borrows_array_views_then_resumes_mutation,
    "auto data = [$n]\nauto view = data.view()\nprintln(view[0])\ndata.push(7)\nprintln(len(data))\n",
    "$n\n2\n"
);
example!(
    views_owned_text_elements,
    "var data: Array[String] = [\"$n\"]\nprintln(data[0])\n",
    "$n\n"
);
example!(
    array_pop_transfers_owned_text,
    "var data: Array[String] = [\"$n\"]\nmatch data.pop():\n\tcase Some(value: String):\n\t\tprintln(value)\n\tcase None:\n\t\tprintln(0)\n",
    "$n\n"
);
example!(
    reads_an_array_parameter_without_consuming_it,
    "func first(data: Array[int]) -> int:\n\treturn data[0]\nauto data = [$n]\nprintln(first(data)); println(data[0])\n",
    "$n\n$n\n"
);
example!(
    infers_a_modifying_array_parameter,
    "func push(data: Array[int], item: int) -> void:\n\tdata.push(item)\nauto data = [2]\npush(data, $n)\nprintln(data[1])\n",
    "$n\n"
);
example!(
    compares_arrays_by_element_order,
    "auto a = [$n, 2]\nauto b = [$n, 2]\nauto c = [2, $n]\nprintln(a == b); println(a != c)\n",
    "true\ntrue\n"
);
example!(
    dictionary_literals_keep_first_position_and_last_value,
    "var d: Dictionary[int, int] = {2: 1, 1: 2, 2: $n}\nfor k: int in d:\n\tprintln(k)\nprintln(d[2])\n",
    "2\n1\n$n\n"
);
example!(
    creates_empty_dictionaries_and_adds_entries,
    "var d: Dictionary[int, int] = {}\nd[1] = $n\nprintln(d[1]); println(len(d))\n",
    "$n\n1\n"
);
example!(
    dictionary_replacement_preserves_key_order,
    "var d: Dictionary[int, int] = {2: 1, 1: 2}\nd[2] = $n\nfor k: int in d.keys():\n\tprintln(k)\nprintln(d[2])\n",
    "2\n1\n$n\n"
);
example!(
    dictionary_reinsertion_appends_key,
    "var d: Dictionary[int, int] = {2: 1, 1: 2}\nd.remove(2)\nd[2] = $n\nfor k: int in d:\n\tprintln(k)\nprintln(d[2])\n",
    "1\n2\n$n\n"
);
example!(
    dictionary_string_queries_borrow_text,
    "var d: Dictionary[String, int] = {\"a\": $n}\nauto key = String(\"a\")\nprintln(key in d); println(\"b\" not in d); println(d[\"a\"]); println(key)\n",
    "true\ntrue\n$n\na\n"
);
example!(
    dictionary_values_follow_insertion_order,
    "var d: Dictionary[int, int] = {2: $n, 1: 2}\nfor v: int in d.values():\n\tprintln(v)\n",
    "$n\n2\n"
);
example!(
    dictionary_equality_is_independent_of_order,
    "var a: Dictionary[int, int] = {1: $n, 2: 7}\nvar b: Dictionary[int, int] = {2: 7, 1: $n}\nprintln(a == b)\n",
    "true\n"
);
example!(
    dictionary_insert_returns_previous_owned_value,
    "var d: Dictionary[int, String] = {2: \"$n\"}\nmatch d.insert(2, \"new\"):\n\tcase Some(old: String):\n\t\tprintln(old)\n\tcase None:\n\t\tprintln(0)\nprintln(d[2])\n",
    "$n\nnew\n"
);
example!(
    matches_scalar_variants_by_exact_type,
    "var v: Variant = $n\nmatch v:\n\tcase value: u8:\n\t\tprintln(0)\n\tcase value: int:\n\t\tprintln(value)\n\tcase _:\n\t\tprintln(1)\n",
    "$n\n"
);
example!(
    heterogeneous_arrays_borrow_variant_elements,
    "var v: Array[Variant] = [$n, true]\nmatch v[0]:\n\tcase n: int:\n\t\tprintln(n)\n\tcase _:\n\t\tprintln(0)\nmatch v[1]:\n\tcase flag: bool:\n\t\tprintln(flag)\n\tcase _:\n\t\tprintln(false)\n",
    "$n\ntrue\n"
);
example!(
    extracts_an_owned_variant_payload,
    "auto v = Variant(String(\"$n\"))\nmatch v:\n\tcase text: String:\n\t\tprintln(text)\n\tcase _:\n\t\tprintln(0)\n",
    "$n\n"
);
example!(
    variant_guard_checks_the_borrowed_copy,
    "var v: Variant = $n\nmatch v:\n\tcase n: int if n < 0:\n\t\tprintln(0)\n\tcase n: int:\n\t\tprintln(n)\n\tcase _:\n\t\tprintln(1)\n",
    "$n\n"
);
example!(
    enum_matches_payloads_exhaustively,
    "enum Count:\n\tEmpty\n\tValue(n: int)\nauto x = Count.Value($n)\nmatch x:\n\tcase Count.Empty:\n\t\tprintln(0)\n\tcase Count.Value(n: int):\n\t\tprintln(n)\n",
    "$n\n"
);
example!(
    enum_values_have_nominal_identity_and_use_hashable_keys,
    "enum Key:\n\tA\n\tB(n: int)\nvar d: Dictionary[Key, int] = {Key.A: $n, Key.B(2): 5}\nprintln(d[Key.A]); println(Key.A != Key.B(2))\n",
    "$n\ntrue\n"
);
example!(
    multiple_enum_payload_fields_are_checked,
    "enum Record:\n\tData(n: int, b: bool)\nmatch Record.Data($n, true):\n\tcase Record.Data(n: int, flag: bool):\n\t\tprintln(n); println(flag)\n",
    "$n\ntrue\n"
);
example!(
    enum_errors_keep_their_nominal_type,
    "enum Failure:\n\tCode(n: int)\ntry:\n\tthrow Failure.Code($n)\ncatch error: Failure:\n\tmatch error:\n\t\tcase Failure.Code(n: int):\n\t\t\tprintln(n)\n",
    "$n\n"
);
example!(
    infers_numeric_specialization,
    "func twice[T: Numeric](value: T) -> T:\n\treturn value + value\nprintln(twice($n) - $n)\n",
    "$n\n"
);
example!(
    specializes_generics_for_multiple_types,
    "func id[T](value: T) -> T:\n\treturn value\nprintln(id($n)); println(id(true))\n",
    "$n\ntrue\n"
);
example!(
    accepts_explicit_type_arguments,
    "func id[T](value: T) -> T:\n\treturn value\nvar n: u8 = id::[u8]($n)\nprintln(n)\n",
    "$n\n"
);
example!(
    infers_generic_array_elements,
    "func first[T](values: Array[T]) -> T:\n\treturn values[0]\nauto data = [$n]\nprintln(first(data)); println(data[0])\n",
    "$n\n$n\n"
);
example!(
    specializes_generic_recursion,
    "func pick[T](value: T, left: int) -> T:\n\tif left == 0:\n\t\treturn value\n\treturn pick(value, left - 1)\nprintln(pick($n, 4))\n",
    "$n\n"
);
example!(
    supports_integral_and_equatable_requirements,
    "func same[T: Integral + Equatable](a: T, b: T) -> bool:\n\treturn (a | b) == a\nprintln(same($n, 0))\n",
    "true\n"
);

example!(
    dictionary_items_borrow_pairs_in_insertion_order,
    "var d: Dictionary[String, int] = {\"a\": $n, \"b\": 3}\nfor (key: str, value: int) in d.items():\n\tprintln(key); println(value)\n",
    "a\n$n\nb\n3\n"
);
example!(
    dictionary_compound_assignment_checks_one_key_in_order,
    "func key() -> str:\n\tprintln(\"key\")\n\treturn \"a\"\nfunc rhs(n: int) -> int:\n\tprintln(\"rhs\")\n\treturn n\nvar d: Dictionary[String, int] = {\"a\": 2}\nd[key()] *= rhs($n)\nprintln(d[\"a\"] == $n * 2)\n",
    "key\nrhs\ntrue\n"
);
example!(
    array_compound_assignment_can_read_the_same_place,
    "auto d = [$n]\nd[0] += d[0]\nprintln(d[0] == $n * 2)\n",
    "true\n"
);

example!(
    scalar_variant_matches_leave_the_owner_available,
    "var v: Variant = $n\nmatch v:\n\tcase n: int:\n\t\tprintln(n)\n\tcase _:\n\t\tprintln(0)\nmatch v:\n\tcase n: int:\n\t\tprintln(n)\n\tcase _:\n\t\tprintln(0)\n",
    "$n\n$n\n"
);
example!(
    dictionary_compound_assignment_keeps_temporary_text_key_alive,
    "var d: Dictionary[String, int] = {\"a\": 0}\nd[String(\"a\")] += $n\nprintln(d[\"a\"])\n",
    "$n\n"
);
