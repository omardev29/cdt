use crate::support::Inputs;

macro_rules! check {
    ($name:ident, $source:literal, $output:literal) => {
        #[test]
        fn $name() {
            let mut input = Inputs::new(stringify!($name));
            let value = input.next(4, 18);
            let n = value.to_string();
            input.expect(
                &$source.replace("$n", &n),
                true,
                &$output
                    .replace("$n", &n)
                    .replace("$plus", &(value + 1).to_string()),
                0,
            );
        }
    };
}

check!(
    initializes_annotated_string_from_literal_and_borrowed_text,
    "var original: String = \"é$n\"\nauto view = original.view()\nvar copied: String = view\noriginal.append(\"!\")\ncopied.append(\"?\")\nprintln(original)\nprintln(copied)\n",
    "é$n!\né$n?\n"
);
check!(
    shared_parameter,
    "func show(text: String) -> void:\n\tprintln(text)\nauto content = String(\"$n\")\nshow(content)\nprintln(content)\n",
    "$n\n$n\n"
);
check!(
    modify_parameter,
    "func extend(text: String) -> void:\n\ttext.append(\"!\")\nauto content = String(\"$n\")\nextend(content)\nprintln(content)\n",
    "$n!\n"
);
check!(
    exclusive_reborrow_through_calls,
    "func extend(text: String) -> void:\n\ttext.append(\"!\")\nfunc twice(text: String) -> void:\n\textend(text)\n\textend(text)\nauto content = String(\"$n\")\ntwice(content)\nprintln(content)\n",
    "$n!!\n"
);
check!(
    read_through_recursion,
    "func show(text: String, n: int) -> void:\n\tif n == 0:\n\t\tprintln(text)\n\telse:\n\t\tshow(text, n - 1)\nauto content = String(\"$n\")\nshow(content, 2)\nprintln(content)\n",
    "$n\n$n\n"
);
check!(
    mutate_through_recursive_component,
    "func a(text: String, n: int) -> void:\n\tif n > 0:\n\t\tb(text, n - 1)\nfunc b(text: String, n: int) -> void:\n\ttext.append(\"*\")\n\ta(text, n)\nauto content = String(\"$n\")\na(content, 3)\nprintln(content)\n",
    "$n***\n"
);
check!(
    consume_returned_parameter,
    "func take(text: String) -> String:\n\treturn text\nauto content = String(\"$n\")\nauto moved = take(content)\nprintln(moved)\n",
    "$n\n"
);
check!(
    consume_through_calls,
    "func a(text: String) -> String:\n\treturn b(text)\nfunc b(text: String) -> String:\n\treturn text\nauto content = String(\"$n\")\nprintln(a(content))\n",
    "$n\n"
);
check!(
    reinitialize_after_move,
    "auto content = String(\"$n\")\nauto previous = content\ncontent = String(\"next\")\nprintln(previous)\nprintln(content)\n",
    "$n\nnext\n"
);
check!(
    branch_conditional_consume,
    "func choose(left: String, right: String, check: bool) -> String:\n\treturn left if check else right\nprintln(choose(String(\"$n\"), String(\"other\"), true))\n",
    "$n\n"
);
check!(
    loan_ends_at_last_use,
    "auto content = String(\"$n\")\nauto view = content.view()\nprintln(view)\ncontent.append(\"!\")\nprintln(content)\n",
    "$n\n$n!\n"
);
check!(
    simultaneous_shared_views,
    "auto content = String(\"$n\")\nauto first = content.view()\nauto second = content.view()\nprintln(first)\nprintln(second)\n",
    "$n\n$n\n"
);
check!(
    views_can_be_aliased,
    "auto content = String(\"$n\")\nauto first = content.view()\nauto alias = first\nprintln(alias)\ncontent.append(\"x\")\nprintln(content)\n",
    "$n\n$nx\n"
);
check!(
    path_specific_last_uses,
    "auto content = String(\"$n\")\nauto view = content.view()\nauto condition = true\nif condition:\n\tprintln(view)\nelse:\n\tcontent.append(\"other\")\ncontent.append(\"!\")\nprintln(content)\n",
    "$n\n$n!\n"
);
check!(
    return_view_of_single_owner,
    "func borrow(text: String) -> str:\n\treturn text.view()\nauto content = String(\"$n\")\nauto view = borrow(content)\nprintln(view)\ncontent.append(\"!\")\nprintln(content)\n",
    "$n\n$n!\n"
);
check!(
    return_view_of_named_argument,
    "func choose(one: String, two: String) -> str:\n\treturn two.view()\nauto first = String(\"1\")\nauto second = String(\"$n\")\nauto view = choose(two: second, one: first)\nfirst.append(\"!\")\nprintln(view)\nprintln(first)\n",
    "$n\n1!\n"
);
check!(
    return_static_text,
    "func title() -> str:\n\treturn \"$n\"\nprintln(title())\n",
    "$n\n"
);
check!(
    return_view_through_two_calls,
    "func a(text: String) -> str:\n\treturn b(text)\nfunc b(text: String) -> str:\n\treturn text.view()\nauto content = String(\"$n\")\nprintln(a(content))\n",
    "$n\n"
);
check!(
    cleanup_on_typed_error_paths,
    "func fail(text: String) -> void:\n\tauto owned = text\n\tprintln(owned)\n\tthrow $n\nauto content = String(\"cleanup\")\ntry:\n\tfail(content)\ncatch x: int:\n\tprintln(x)\n",
    "cleanup\n$n\n"
);

check!(
    writes_fixed_array_elements,
    "var values: [int; 3] = [1, $n, 3]\nvalues[0] = values[1] + 1\nprintln(values[0])\nprintln(values[1])\n",
    "$plus\n$n\n"
);
check!(
    reads_a_borrowed_array_view,
    "var values: [int; 3] = [$n, 2, 3]\nauto view = values.view()\nprintln(view[0])\nprintln(len(view))\n",
    "$n\n3\n"
);
check!(
    iterates_over_a_borrowed_slice,
    "var values: [int; 1] = [$n]\nauto view = values.view()\nfor value: int in view:\n\tprintln(value)\n",
    "$n\n"
);
check!(
    writes_after_the_last_use_of_an_array_view,
    "var values: [int; 1] = [1]\nauto view = values.view()\nprintln(view[0])\nvalues[0] = $n\nprintln(values[0])\n",
    "1\n$n\n"
);
check!(
    splits_and_writes_two_disjoint_regions,
    "var values: [int; 4] = [0, 0, 0, 0]\nmatch values.split_at(2):\n\tcase Ok((left: Slice[int], right: Slice[int])):\n\t\tleft[1] = $n\n\t\tright[0] = $n\n\t\tprintln(left[1]); println(right[0])\n\tcase Err(failure: BoundsError):\n\t\tprintln(failure)\nprintln(values[2])\n",
    "$n\n$n\n$n\n"
);
check!(
    splits_an_exclusive_slice_again,
    "var values: [int; 4] = [0, 0, 0, 0]\nmatch values.split_at(3)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tmatch left.split_at(1)?:\n\t\t\tcase (head: Slice[int], middle: Slice[int]):\n\t\t\t\thead[0] = $n\n\t\t\t\tright[0] = $n\n\t\t\t\tmiddle[1] = $n\n\t\tprintln(left[2])\nprintln(values[3])\n",
    "$n\n$n\n"
);
check!(
    immutable_split_remains_a_shared_view,
    "const values: [int; 3] = [$n, 0, $n]\nmatch values.split_at(1)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tprintln(left[0]); println(right[1]); println(values[0])\n",
    "$n\n$n\n$n\n"
);
check!(
    allows_empty_slice_at_an_endpoint,
    "var values: [int; 1] = [$n]\nmatch values.split_at(1)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tprintln(len(right)); println(left[0])\n",
    "0\n$n\n"
);
check!(
    returns_bounds_error_as_data,
    "var values: [int; 1] = [$n]\nmatch values.split_at(-1):\n\tcase Ok(_):\n\t\tprintln(values[0])\n\tcase Err(failure: BoundsError):\n\t\tprintln(failure)\n",
    "split position is outside the array or slice\n"
);
check!(
    propagates_bounds_error_to_typed_catch,
    "var values: [int; 1] = [$n]\ntry:\n\tauto parts = values.split_at(3)?\ncatch failure: BoundsError:\n\tprintln(failure)\nprintln(values[0])\n",
    "split position is outside the array or slice\n$n\n"
);
check!(
    returns_a_slice_from_one_slice_parameter,
    "func identity(view: Slice[int]) -> Slice[int]:\n\treturn view\nvar values: [int; 1] = [$n]\nauto chosen = identity(values.view())\nprintln(chosen[0])\n",
    "$n\n"
);
check!(
    preserves_scalar_copy_inside_fixed_arrays,
    "var values: [int; 1] = [$n]\nauto saved = values\nvalues[0] = 0\nprintln(saved[0])\nprintln(values[0])\n",
    "$n\n0\n"
);

check!(
    shared_ownership_for_observed_immutable_aliases,
    "func read(text: String) -> void:\n\tprintln(text)\nconst first: String = String(\"$n\")\nconst second: String = first\nread(first); read(second)\n",
    "$n\n$n\n"
);
