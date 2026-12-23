# C∆ 2027 draft standard

**Status: open draft.** C∆ is a statically typed language with explicit declaration types, ownership inference, and tab-indented blocks. cdt is its planned transpiler, with a Rust backend. Backend implementation notes and optional verification describe cdt capabilities. They are separate from the language conformance contract.

## 1. Edition selection and compatibility

C∆ 2027 is the first standard. The year identifies the source language and standard library independently of the cdt release, Rust toolchain, and compilation target. The text may change while 2027 is open. Compatibility applies after an edition is closed.

```toml
[package]
standard = 2027
```

`cdt -std=2027 src/main.cdt` selects 2027 for the entry package, overriding its manifest. When neither source specifies a year, the default is 2027. Each dependency retains its own manifest edition or the same default. The driver fixes the effective edition before reading source, including in script, check, Rust export, and verification modes. An unavailable year is an error that lists the supported years. `-std=2040` illustrates a future edition selection.

A closed edition fixes accepted syntax, keywords, name and overload resolution, types, defined observable behavior, and its library contracts. A conforming program compiled again by a later cdt supporting that edition retains its specified validity and behavior on the same target under the same external conditions. Future keywords, prelude imports, and overload changes apply only to the appropriate edition. A package changes editions explicitly. Correcting a compiler defect restores the behavior specified for the selected year. The exact Rust output, internal organization, and a general binary ABI between cdt versions are outside the source compatibility contract.

Packages in different editions may exchange types and public contracts that the compiler can check and adapt. An incompatible boundary is diagnosed at the import or call. The compiler records each package's year in semantic metadata, resolution, cache keys, Rust exports, and verification records. Conformance fixtures are maintained per supported edition.

## 2. Source, literals, and blocks

Source files use UTF-8 and accept LF and CRLF. Identifiers start with an ASCII letter or underscore and continue with ASCII letters, digits, or underscores. Keywords are case-sensitive. Leading tabs specify indentation. Changes on code lines produce `INDENT` or `DEDENT` tokens, and a dedent must land on an existing level. Blank and comment-only lines do not change indentation. Spaces separate tokens and are invalid in the leading indentation of a code line. Block headers end with `:` and their bodies start on the next logical line at one additional tab. Blocks contain at least one statement or the members required by their grammar.

`//` starts a line comment. `/*` ends at the first `*/`. Comment markers in string text belong to the string. Inside parentheses, brackets, or braces, line breaks and indentation can continue an expression. A semicolon separates simple statements on the same line and is optional at the end of the line. The lexer matches the longest operator first, for example `>>=` before `>>` or `>`.

Decimal integer literals can also be written in hexadecimal with `0x`, octal with `0o`, and binary with `0b`. A decimal float uses a decimal point followed by a digit, or an `e` or `E` exponent with an optional sign. `1e-3` is a float and `1..3` is a range. An underscore separates digits within one part of a literal. Prefix signs are unary operators. Context selects a representable type. The default kinds are `int` and `float`. Numeric suffixes are reserved for a future edition.

Double-quoted strings accept Unicode and the escapes `\n`, `\r`, `\t`, `\\`, and `\"`. In `"Age: {age}"`, each hole is a C∆ expression whose type has a text representation. Holes evaluate once in written order. `{{` and `}}` produce literal braces. Nested delimiters, strings, and comments in a hole follow expression lexical rules. Interpolation yields an owned `String`. Without interpolation, the literal keeps its contextual type or literal view type. Formatting details can be expressed by a text operation before interpolation.

```cdelta
var height: int = 2; var width: int = 3
if height > 0 and width > 0:
	println(height * width)
```

### Diagnostics for people

C∆ is designed for people and the mistakes they make. A conforming implementation must explain each primary error in terms of C∆ and state why the input is invalid. When an error has a source location, it must identify the file, line, and column, show the smallest useful source span, and point to related locations when they explain the failure. For example, an out-of-scope use points to the use and, when identifiable, the declaration whose scope ended.

When the context supports a likely correction, the implementation must offer a specific suggestion such as “did you mean `println`?” This includes misspelled keywords, standard library calls, and names visible in the relevant scope. The suggestion must respect name resolution and suppress guesses when several plausible fixes compete. Diagnostic recovery must prioritize independent primary errors, suppress duplicates and cascades, and summarize additional errors when displaying all of them would bury the useful ones. Toolchain and internal failures should explain the failing boundary in plain language. Provide a readable trace when it is needed to diagnose the failure, with original C∆ locations whenever a source map can recover them. The exact wording and presentation may vary by implementation.

## 3. Declarations and control

`var name: Type = expression` introduces a mutable binding. The type and initializer are required for local variables. The initializer runs before the binding is in scope. Blocks introduce lexical scopes. Repeating a binding in the same scope is invalid, and an inner local may shadow an outer name. Reads require an initialized and available value on every reachable path. Assignment preserves the declared type. Fields follow their class construction and property rules.

`auto name = expression` introduces a mutable local whose static type is the type of its initializer. The initializer is required, is checked without an expected type from the declaration, and runs once before the name enters scope. Numeric literals still follow contextual typing within the initializer and otherwise use their normal defaults. Once inferred, the type is fixed and assignment follows the same rules as `var`. Use `auto` when the initializer makes the type clear, as in `auto tally = Score.new()`. Use `var tally: Score = …` when the annotation supplies a useful type, for example to select a narrower numeric width. Fields, parameters, and exported declarations keep their explicit types.

`const name: Type = expression` declares an immutable binding. Its initializer may depend on runtime data and evaluates once when control reaches the declaration. A module-level binding initializes once according to package initialization dependencies. Observable effects and failures are preserved. An optimizer may fold a proven initializer and inline its reads when profitable.

### Mandatory static evaluation and inlining

`constexpr name: Type = expression` declares an immutable binding whose initializer must be evaluated statically. Each semantically checked call to a `constexpr func` must also resolve statically, even in an ordinary expression. Arguments must be available to the evaluator, including a method receiver. A call inside a `constexpr func` can depend on that function's parameters and is evaluated with their concrete values at the enclosing invocation. cdt resolves the computation during transpilation before emitting Rust. Another conforming implementation can resolve it during compilation. The requirement holds at `-O0`. The output may materialize or represent the result, but cannot defer the required computation to execution. Failure to resolve it is a compilation error.

The evaluator uses target semantics. It supports pure deterministic calculations, local mutation without external effects, calls to other `constexpr` functions, and built-in operations designated for static evaluation. I/O, clocks, randomness, FFI, and external mutable state are outside that evaluation. A `constexpr` method must resolve statically and cannot change the evaluation phase of a method it overrides. An ordinary `const` is a valid static input only when its initializer can itself be evaluated under these rules, without an optional optimization pass. Dynamic inputs, invalid operations, an escaping propagated error, and exceeded evaluation limits produce a diagnostic at the required use. An `Err` returned as data can be a valid static result. Other contexts that require constant expressions, including fixed array lengths and default arguments, retain that requirement.

`inline` is an optimization hint. On a function it favors inlining its calls; on a `var`, `auto`, `const`, or `constexpr` declaration it favors integrating uses or eliminating storage when that preserves behavior. The implementation preserves the number and order of effectful evaluations, mutation, identity, borrowing, and destruction. It may ignore the hint and may apply the same optimizations to unmarked declarations. A field or a concrete method can carry `inline`. In a combination of modifiers, `inline` precedes `constexpr` and `export` comes first.

```cdelta
constexpr func square(n: int) -> int:
	return n * n

export constexpr SIXTEEN: int = square(4)

inline func increment(n: int) -> int:
	return n + 1

func main() -> void:
	const sample: int = random()
	inline const next: int = increment(sample)
	println(next)
```

`if`, `elif`, and `else` execute the first applicable branch. Conditions use the truth-value rules below. `while` checks its condition before each iteration. `break` and `continue` affect the innermost loop. A conditional expression is `result if condition else alternative`. Its branches agree in type, and only the selected branch evaluates. `return` ends a function. A non-`void` function returns a value or leaves through an inferred error path.

C∆ files use `.cdt`. A normal executable requires a `main` function. `--script` wraps top-level statements in a generated entry point and conflicts with an explicit `main`. Both forms can have declarations. Importable modules contain declarations. `main` returns `void` for exit status zero or `int` in the range 0–255. An uncaught propagated C∆ error produces a diagnostic on stderr and status 1.

## 4. Calls, overloads, and operators

A call evaluates its receiver, then its explicit arguments once in written order. Positional arguments precede named arguments, which use `name: expression`. A parameter binds once. Default parameters follow ordinary required parameters and precede the variadic parameter, if any. Defaults are constants checked in the signature's scope. The compiler arranges evaluated arguments in parameter order and fills omitted parameters with their defaults.

Overloads can differ in parameter types, arity, or presence of a variadic parameter. Parameter names, default values, return types, effects, and generic restrictions alone do not distinguish declarations with the same parameter shape. Generic parameter renaming does not change that shape.

The compiler binds arguments against accessible candidates and checks generic instantiation and type requirements. Typed numeric values must match the parameter type. Representable literals can take a contextual type. Among viable candidates, prefer in order:

1. A fixed-arity candidate.
2. The candidate requiring fewer default arguments.
3. The candidate giving more numeric literals their default type.
4. A non-generic candidate.

A remaining tie is diagnosed with the candidate signatures. A named argument, explicit type, or conversion can disambiguate a call. The expected return type can complete generic inference and does not break overload ties. Ownership and error analysis happen after selection. A failure there does not choose another overload. Explicit generic arguments use `function::[Type](value)`. Public parameter names, defaults, and overload sets are part of the source API.

```cdelta
func scale(value: int, factor: int = 2) -> int:
	return value * factor

func scale(value: float, factor: float = 2.0) -> float:
	return value * factor

var points: int = scale(10, factor: 3)
var measurement: float = scale(2.5)
```

| Precedence, highest first | Operators |
| --- | --- |
| 1 | Member access, call, indexing, postfix `?` |
| 2 | Exponentiation `**` |
| 3 | Prefix `+`, `-`, `~` |
| 4 | `as Type` |
| 5 | `*`, `/`, `%` |
| 6 | `+`, `-` |
| 7 | `<<`, `>>` |
| 8 | `&` |
| 9 | `^` |
| 10 | `\|` |
| 11 | `..` |
| 12 | `==`, `!=`, `<`, `<=`, `>`, `>=`, `in`, `not in` |
| 13 | `not` |
| 14 | `and` |
| 15 | `xor`, `xnor` |
| 16 | `or`, `nor` |
| 17 | `result if condition else alternative` |

Exponentiation associates to the right, and the conditional associates to the right in its `else` branch. Binary bitwise and Boolean operators at the same precedence associate to the left. Assignment is a statement. Comparisons do not chain. Write `1 < 2 and 2 < 4` instead of `1 < 2 < 4`.

### Boolean operators

`if`, `elif`, conditional expressions, `while`, `not`, `and`, and `or` accept these operand types for truth testing:

| Operand type | True when |
| --- | --- |
| `bool` | The value is `true`. |
| Integer or float | Compare once with zero using `!=`. Positive and negative nonzero numbers, infinities and NaN are true. Both signed zeros are false. |
| `str` or `String` | The string is nonempty. |
| `Array[T]` or a fixed array | The array contains at least one element. |

Other types, including `Result`, `Option`, slices and dictionaries, require an explicit Boolean test. Truth testing evaluates the operand once and reads it without transferring ownership. `not`, `and` and `or` produce `bool`. `and` evaluates its right operand only if the left is true. `or` evaluates it only if the left is false. `nor`, `xor`, and `xnor` take `bool` operands. `nor` evaluates its right operand only if the left is false. `nor` is the negation of `or`. `xor` tests inequality and `xnor` tests equality, with both operands evaluated left to right. `a nor b nor c` means `(a nor b) nor c`. Use `not (a or b or c)` for the negation of a three-term disjunction.

Boolean values support equality. Ordering requires an orderable type, so both `false < true` and `false < 1` are invalid. There is no implicit Boolean-to-integer conversion.

For `and`, `or`, and `nor`, the semantic constant rules may prove that the right operand is skipped. In that case, the compiler only lexes and parses the right operand. It skips name resolution, semantic macro expansion, type checking, effects, and ownership analysis there. `false and unknown()` and `false and (1 / 0 == 0)` both yield false. Syntax errors remain errors. If the left side depends on execution, the right side is checked even when an optimizer later removes it. `xor` and `xnor` always check both operands. Ordinary `if` bodies still receive normal semantic checking.

### Numeric and bitwise operators

Ordinary numeric operands have the same type. A typed float operand can contextualize an integer literal when the integer is exactly representable. With `x: float`, `x + 1` is valid. Without a type context, `1 + 2.0` has differing default operand types and is invalid. Typed variables do not promote implicitly. Shifts and powers have their own rules.

Integer arithmetic is checked in every profile. Explicit modular operations such as `wrapping_add` and `wrapping_mul` wrap at the operand width. Checked library operations such as `checked_add` and `checked_div` return a result. Division truncates toward zero and a nonzero remainder has the dividend's sign. Directly negating the numeric literal for the minimum signed integer permits that minimum, for example `-9223372036854775808` for `int`. The corresponding positive literal is out of range. Negating a variable holding that minimum overflows.

cdt runs [static safety analysis](static-analysis.md) on typed IR before optimization. It rejects proven fatal operations on unconditional paths, including checked integer overflow, invalid shifts, invalid range steps and invalid direct indexing. It propagates values, narrows intervals along branches and analyzes bounded loops and direct calls. Failures on conditional paths can produce warnings. Unknown facts preserve runtime checks. Operations returning a recoverable `Result` keep their normal semantics. Optimization levels do not change these rules.

These optional profiles are cdt extensions. A successful strict analysis applies to the [supported typed IR model](static-analysis.md#strict-analysis), with the declared input contracts. Runtime checks remain in force. Other conforming compilers need not use the same solver or support these profiles.

The minimum signed value divided by `-1` overflows. Its remainder by `-1` is zero, including on a backend where the native remainder operator would fail. Integer division and remainder by zero are invalid. When the semantic rules establish a zero divisor and that the operation must be evaluated, cdt diagnoses the source. When this depends on execution, evaluation retains a fatal check. A semantically short-circuited operand does not trigger the diagnostic. Optimization levels do not change those rules.

Power is right-associative. `2 ** 3 ** 2` is 512, and `-2 ** 2` is −4. The right operand admits a prefix. A signed or unsigned integer base requires a nonnegative integer exponent, retains the base type, and checks overflow. The full exponent must be checked before narrowing it or used directly in an exponentiation-by-squaring implementation. A floating base accepts a nonnegative integer or floating exponent. A known negative or NaN exponent is diagnosed during source checking, and encountering one at runtime is fatal. Supported floating powers follow the Rust operation, including its NaN and infinity result rules. `0 ** 0` yields one. A floating power may fold only when the target's semantics can be preserved.

`&`, `|`, `^`, and `~` operate on fixed-width integer bits, with two's complement for signed types. Binary bitwise operands have the same type except for shifts. Evaluation is left to right, and the result keeps the left operand type. A shift amount can have any integer type and must be in `[0, width)`. An invalid amount known during checking is diagnosed. An invalid runtime amount is fatal. Left shifts discard high bits and fill with zeros. Right shifts zero-fill unsigned values and sign-extend signed values. `checked_shl` and `checked_shr` expose invalid counts as data.

### Compound assignment

`+=`, `-=`, `*=`, `/=`, `%=`, `**=`, `&=`, `|=`, `^=`, `<<=`, and `>>=` require a readable mutable destination. The operator's ordinary checks apply and its result must match the destination type.

The operation identifies the destination once, reads its previous value, evaluates the right expression, and writes once. Receivers, indices, and keys with effects are evaluated once. A property's getter runs for the read and its setter runs only when the store is reached. Dictionary compound assignment requires an existing entry. A move, replacement, or structural mutation on the right that can invalidate the saved destination is rejected. Reading that destination on the right is permitted under the borrowing rules.

## 5. Types, conversions, and values

| Type | Meaning |
| --- | --- |
| `bool` | `true` or `false`. |
| `int`, `i8`–`i64`, `u8`–`u64`, `usize` | `int` is signed 64-bit. Explicit widths have their indicated sign and width. `usize` follows the target. |
| `float`, `f32` | IEEE 754 binary64 and binary32, respectively. |
| `str`, `String` | Borrowed and owned UTF-8 text. |
| `Array[T]`, `[T; N]`, `Slice[T]` | Dynamic contiguous array, fixed inline array, and contiguous view. |
| `Dictionary[K, V]` | Ordered dictionary with distinct key and value types. |
| `Variant` | Dynamic container that preserves the concrete payload type. |
| `Option[T]` | `Some(value)` or `None`. |
| `Result[T, E]` | `Ok(value)` or `Err(error)` as data. |
| `Ref[C]`, `Ref[C]?` | Checked non-null or nullable reference to a class instance. |
| `void` | No returned value, or a payload-free success of `Result[void, E]`. |

`value as Type` is permitted when every value of the source type can be represented in the destination without loss. Widening an `i32` to `int` qualifies. Narrowing `int` to `i32` uses `convert(value, i32)`, even when analysis can see the specific argument. `convert(value, Type)` returns `Result[Type, ConversionError]` and checks the concrete value. It reports range, fractional, and precision loss. Non-finite floats cannot convert to integers. A floating-to-floating conversion preserves the NaN category without guaranteeing its payload. The target decides the width of `usize` before conversion checks. Use explicit truncation, rounding, or approximate operations when value changes are intended.

IEEE equality makes NaN unequal to every value, including itself, and makes positive and negative zero equal. Ordered comparisons with NaN are false. `std.math.total_cmp` distinguishes signed zeros and orders NaNs. In a mandatory static context, a floating calculation must have semantics guaranteed by the target model. If the evaluator cannot guarantee them, it reports an error. An ordinary `const` may retain the calculation at runtime. The host's floating behavior does not determine target constants by default.

Arrays and slices compare length and elements in order if their elements admit equality. Dictionaries compare entries independent of insertion order, and enums compare variant and payload. Classes admit value equality only if they declare a read-only, non-propagating `func equals(other: Class) -> bool`. Reference identity is queried separately by `same_ref(a, b)`. Two absent nullable references have the same null identity.

Indexing starts at zero. Fixed arrays store elements inline, dynamic arrays own contiguous storage, and slices borrow a region. A direct invalid index is fatal. `.get(i)` returns absence for a negative index or one beyond the collection, including indices not representable at the target width. On success it returns a copy when the elements are copyable or a checked borrowed view where required. Dynamic-capacity changes cannot invalidate live element views. Array literals use brackets. The expected type distinguishes a dynamic array from a fixed one, whose length must match the literal.

`Array` takes one element type. A homogeneous array lowers to `Vec<T>` in Rust. Use a user enum for a closed heterogeneous set or `Array[Variant]` for an open one. A `Variant` accepts a concrete representable C∆ type, including a class or a type exposed by a native Rust adapter. Its tag is the exact nominal type with concrete generic arguments. Extraction is a checked annotated pattern and follows the original ownership mode. Conversions or upcasts are explicit. Matching the open payload set requires a wildcard or a binding that covers the whole variant. The first implementation supports owned and static-lifetime payloads, for example via safe Rust `Any`. Scoped borrowed payloads require tracked source lifetimes and a later backend representation. Until that is available, unsupported escaping or retained borrows are diagnosed.

`null` inhabits nullable class references, including `Ref[Dyn[C]]?`. It can lower to Rust `Option`. Presence must be established before access. Checking a stable local with `r != null` refines it on the true path, and `r == null` on the false path. A reassignment or potentially mutating call invalidates the refinement. In an `and`, the left true-path information may refine the right operand. A match can use `case null` and an annotated non-null binding. Converting a class place to a reference through the expected `Ref` type borrows from its owner. A polymorphic view requires an explicit `Dyn[Base]` type.

## 6. Ownership, lifetime, and generics

Instances and owned values start with unique ownership. Copyable scalars and aggregates classified as copyable may copy by value. Owned classes or containers transfer when consumed and borrow when viewed. Deep copies require an explicit operation. A moved binding needs reinitialization before reading.

cdt infers one parameter mode per instantiated function. The fixed priority is consume, modify, read. Holding or returning an argument as an owner normally consumes it. Mutating the caller's object without taking ownership needs an exclusive loan. Observing an owner without keeping it uses a shared loan, while a copyable scalar can pass by value. Reassigning a local parameter binding differs from mutating the caller's object. Ordinary and base constructor arguments follow the same rules. A constructor that stores an owned `String` moves it into the field. A constructor that observes that value can borrow it. A stored `int` is copyable.

Inference works over resolved call graphs and reaches a fixed point per recursive component. The public parameter mode is part of the API metadata. Changing an exported function from borrowing to consuming can break callers even if the written signature is unchanged. Ownership modes do not change with optimization or the caller's later argument use. Foreign adapters publish their ownership requirements.

A loan ends at its last use on each control path. Shared readers can coexist with one another, and a writer needs exclusivity. An exclusive original is suspended while a reborrow is active. Distinct fields, distinct constant indices in a fixed array, and the views from `split_at` can be recognized as disjoint. Two arbitrary dynamic indices do not establish disjointness. A returned reference needs a single identifiable argument or static storage origin. The initial implementation accepts local views and single-origin returns. Borrowed content in aggregated classes, collections, and `Variant` is phased separately. Owned values are destroyed in reverse order within their scope, including on normal typed error propagation.

A variable declared with `var name: String = text` owns a copy when the initializer has type `str`. The initializer is evaluated once. Its annotation supplies the request for an owned copy, including when the initializer is a borrowed view or a text literal. This rule applies only to initializers of `var` declarations with declared type `String`. `String(text)` explicitly creates the same owned copy and can be used with `auto`. An ordinary text literal on its own has type `str`.

```cdelta
var greeting: String = "Hello"
var view: str = "Hello"
var copy: String = view
auto another = String(view)
```

`owner.view()` borrows a read-only text or array view from a named owner. `owner.append(text)` mutates a writable `String` and needs an exclusive loan of its storage. On a fixed array or an existing slice, `split_at(cut)` returns a pair of views in a checked result. A pair pattern such as `case Ok((left: Slice[int], right: Slice[int])):` binds both halves. Their ability to write comes from the source loan.

When a typed flow requires two concurrent owners of an eligible C∆ instance and a loan cannot cover the uses, cdt can select reference-counted storage. This is a semantic decision, independent of `-O`. It applies to read-only sharing without an external resource that requires unique destruction. A write requires proving exclusive access again. Foreign ownership transfers and non-shareable values retain the unique transfer or cause a diagnostic if the proposed use is inconsistent. A single-threaded backend can use `Rc`, destroying the object at the last owner. `-verbose-rust` identifies such promotions. Implicit cross-thread sharing is outside this initial model.

Generics are statically checked and specialized. `T: Numeric` allows same-type `+`, `-`, `*`, `/`, and `%`. `Integral` includes those numeric requirements and adds bitwise and shift operations. `Equatable` permits equality. Combine built-in requirements with `+`. The body is checked against the declared requirements and each instantiation must satisfy them. When arguments and expected result do not determine the type arguments, supply them explicitly. A final `...name: T` accepts zero or more homogeneous values. It provides a borrowed slice for the duration of the call. A consumer that needs owned data must obtain it explicitly.

## 7. Iteration, matching, errors, and classes

`a..b` includes `a` and excludes `b`. Both bounds are evaluated once. This ascending range is empty when its lower bound is greater than or equal to its upper bound. Its iteration binding has an explicit type, as in `for i: int in 0..10:`. Iterating a slice can borrow its elements.

Prefer `a..b` in C∆ for an ascending loop with a unit step. Use `range()` when a step, descending iteration, or a reusable range value makes the intent clearer.

The prelude function `range(stop)`, `range(start, stop)`, or `range(start, stop, step)` returns a reusable, immutable `Range` of `int` values. Like Python, it defaults to start `0` and step `1`. Its stop is exclusive in either direction. A positive step yields values strictly below stop, and a negative step yields values strictly above stop. A direction mismatch or equal start and stop gives an empty range. Arguments are positional `int` values, evaluated once in written order. A zero step is a fatal error when evaluated. An implementation may diagnose a provably unavoidable zero step during checking. The fixed-width `int` domain applies to inputs and yielded values, and crossing a boundary while advancing terminates iteration without wrapping.

`for i in range(5):` iterates from `0` to `4` and infers the immutable binding `i: int`. The same rule applies to any expression of type `Range`, and an explicit `i: int` is also valid. The iterable is evaluated once per loop entry. Other iteration binding and pattern annotations follow their existing rules.

```cdelta
auto countdown = range(5, 0, -2)
for i in countdown:
	println(i) // Prints 5, 3, 1 on separate lines.
```

`match` evaluates its subject once and tests cases in source order. Patterns include literals, tuples, enum variants, annotated bindings, and `_`. Bindings are local to the case. Matching must be exhaustive. A guarded case contributes only partial coverage. During the guard, copyable values can be copied and owned payloads can be borrowed for reading. A guard may not consume the payload or mutate it through an alias. Moves occur only when the guard succeeds. If the guard fails, later cases still see the original value. Enums are nominal, closed variant sets and can carry typed payloads. A qualified variant is both a constructor and a pattern.

`Result[T, E]` is ordinary data and its value may be discarded as a statement without a special diagnostic. In particular `print` and `println` return a result that a program may discard, match, or explicitly propagate. The postfix `?` takes the inferred error channel even inside a function whose declared return type is `Result`. `return Err(error)` returns an error as data. The two paths can coexist. `throw expression` initiates typed error propagation.

`try` checks its body and `catch error: Type:` consumes that exact error type. The last handler may be `catch error:`, which receives a closed inferred union of the remaining types. A match can unpack it with typed patterns and `throw error` can propagate the types still present. A handler's own errors go to the enclosing scope. Inference reaches a fixed point through recursive functions, removes handled cases, and records the remaining types in public metadata. The Rust backend normally uses `Result` and an enum when an error set has multiple members. If a function also returns a `Result` as data, both layers are preserved.

Fatal runtime checks, such as integer overflow, invalid integer division, and direct out-of-bounds indexing, remain active in every profile and bypass `catch`. Fatal termination makes no destructor guarantee for abandoned scopes. Normal returns and typed error propagation retain ordinary destruction. An optimization must preserve the fatal paths and all preceding observable effects.

Classes own state by value and can have fields, properties, and methods. They may extend one base class. An `abstract class` cannot be constructed and can declare abstract methods without bodies. A concrete class implements inherited abstract methods. An override must explicitly use `override`, retain the base parameter and return types, and fit the base mode and error contracts. An override can narrow the error set. Abstract method effects are inferred from the closed source graph of implementations and recorded in signatures. User-defined interfaces are deferred.

Class members are public by default. Labels `private:` and `public:` change visibility for following members until another label or the end of the class. Each label has at least one following member. A label uses the same indentation as its members and does not open a new block. A private member is accessible in its declaring class. Inherited fields keep their visibility and cannot be redeclared. A property's accessors inherit its visibility. A local name takes precedence over a member, then the module's names. Explicit `self` disambiguates member access. The receiver mode is inferred.

```cdelta
export class Score:
	private:
	var points: int = 0
	public:
	func add(amount: int) -> void:
		points += amount

	func total() -> int:
		return points
```

`Class.new(...)` constructs an instance and invokes `func _init(...) -> void`. A derived constructor calls `super._init(...)` before using its base. An incomplete receiver cannot escape or invoke an overridable method. The backend assembles initialized fields, and a typed early error destroys the initialized locals. A zero-argument initializer may be synthesized if all fields have initial values and the base needs no arguments.

A property declares `get:` and `set(value):` blocks after its typed declaration. Both can also be linked to named methods with `get = method` and `set = method`, together on one line or in an indented list. A property uses a consistent style for its accessors. Within its own getter, reading the property name accesses the backing slot. Within its own setter, writing that name accesses the slot. The same rule applies in a linked accessor method. An access through a separate function follows normal getter or setter dispatch. Initializers write the backing slot directly, and operations without a corresponding accessor use the field. A computed property may omit the initializer when both operations are supplied and the backing slot is unused. The checker rejects use of an uninitialized backing slot. Setter values and getter results are checked against the property's declared type.

A Rust backend can represent a base as a subobject and dispatch concrete calls statically. An explicit `Ref[Dyn[Base]]` is a borrowed dynamic view, representable as a trait object reference without allocating. The full receiver identity is retained for dynamic dispatch and the subobject provides inherited storage. Type-erased ownership needs explicit indirect storage under the language's supported ownership rules. Owning conversion from derived to base is restricted to preserve identity, destruction, and dispatch. Generic methods through a dynamic receiver remain outside the initial supported representation.

### cdt 0.9 implementation

cdt represents concrete instances as Rust structs with embedded base storage. A borrowed dynamic view uses a closed enum of references to the possible concrete descendants in the compiled graph. Its dispatch preserves the entire concrete receiver and uses no heap allocation. The initial reference implementation provides shared views. Concrete methods may mutate a named owner through the normal inferred exclusive receiver mode. Class reference payloads stored in fields, exclusive reference views, and generic methods through dynamic views are outside this first implementation. A class provides one method per member name in this release.

Constructors initialize locals in base and field declaration order, then assemble the value. Class storage is unavailable as a complete receiver during that initialization. Constructor code can access initialized fields directly and an explicit `super._init(...)` must be its first statement. Field initializers write the backing slot. On typed early error, Rust releases the initialized locals, including an initialized base. A non-null pattern on a nullable reference binds a checked shared view.

### Nested functions and static namespaces

A synchronous `func` declaration inside a block is visible from its
declaration to the end of that block, including nested blocks and its own
body. Nested functions can read or mutate visible outer bindings according
to the ordinary ownership rules. Each call observes the enclosing binding
at that point. A nested function can call other visible local functions.
Nested functions are scoped callable declarations. The current backend
supports nongeneric, nonvariadic signatures and direct calls.

```cdelta
static class GameManager:
	var money: int = 0

	func deposit(amount: int) -> void:
		GameManager.money += amount

func main() -> void:
	auto amount = 5

	func grant() -> void:
		GameManager.deposit(amount)
		amount += 1

	grant()
	println(GameManager.money)
```

A `static class` is a namespace with one copy of each static field per
program. Its methods have no receiver. Its fields have explicit
initializers and use plain numeric or Boolean storage in the initial
implementation. It has no constructors or inheritance. An ordinary
class can declare a `static func` and call it through its class name.
Access labels and exports apply to the static namespace. Each individual
field read or write is synchronized. A read-modify-write sequence such as
`+=`, and any method coordinating multiple accesses, requires external
synchronization when concurrent callers need an atomic transaction.

## 8. Modules, exports, and packages

A package has sources, a `cdt.toml` manifest, and dependency aliases. Module paths resolve relative to the package's source root. An entry file uses the nearest manifest found in its ancestor directories. The current directory is not an implicit module search path. The frontend registers top-level types and signatures before checking bodies. Functions and types can refer across module cycles. A cycle in value initialization is rejected with its dependency path.

An explicit member import can reach internal symbols from another module in the same package. `export` adds a top-level `const` or `constexpr` binding, function or overload, class, enum, or re-export to the package API. Class member visibility is independent of export status. `import file` and `import file.*` introduce a module named `file`. If `folder.file` resolves to a module, `import folder.file` and `import folder.file.*` both bind it as `file`. If a path resolves to a member, as in `import file.Member`, the import binds the member's final name. `as name` sets an explicit alias. For source modules, `import file as *` introduces exported declarations directly, including within a package. Visible alias or import collisions are errors. Qualification and import aliases disambiguate.

`using file.Member` begins with an already visible module, resolves a qualified path with ordinary access checks, and introduces its last name from that line to the end of the current scope. It retains the symbol identity, visible overloads, and nominal types. It has no runtime value. Module-level `export using file.Member` explicitly re-exports an accessible alias. It does not expose a symbol inaccessible in its original package.

```cdelta
// score.cdt
export const LIMIT: int = 100

export class Score:
	func value() -> int:
		return LIMIT
```

```cdelta
// main.cdt
import score
using score.Score

func main() -> void:
	auto tally = Score.new()
	println(tally.value())
```

The first edition accepts local package paths relative to their manifest and Git dependencies pinned to a full commit revision. A Git update is explicit. Cargo resolves Rust dependencies and foreign adapters retain their link provider. The declaration supplies the import alias.

```toml
[package]
standard = 2027

[dependencies.cdelta.metrics]
path = "vendor/metrics"
```

A C∆ dependency may restrict selection with a `target` triple, a `profile` of `debug` or `release`, and `cfg` set to a Boolean configuration name or its negation with `!`. Supplied conditions must all hold. They use the configuration of the package declaring the dependency. Each package checks its sources with its own edition and directive configuration.

A workspace uses one `cdt.lock`. It records package identity, origin, revision where applicable, effective edition, and resolved graph edges with target and profile conditions. Directive configurations that change the dependency graph need identifiable resolutions. A build selects the applicable subset and validates it against the manifests. The corresponding Rust build keeps its Cargo locks. Changing a revision, resolution condition, or effective edition can require updating the lock. `--locked` checks before artifact production. Content changes in a local dependency invalidate caches even when its locked identity is unchanged.

The [native package command specification](native-packages.md) defines cdt 0.10's interface for populating these manifests and the lockfile. Cached and vendored C∆ packages have the same source-level import and visibility rules.

## 9. Transpilation directives and constant evaluation

`#if`, `#elif`, `#else`, and `#endif` each occupy a complete logical line. Conditions allow Boolean literals, built-in flags, configured names, indicators introduced by `#define`, `defined(NAME)`, `!`, `&&`, `||`, and parentheses. The three Boolean operators bind in that order, strongest first. Binary directives short-circuit. An unknown name is diagnosed when read as a Boolean value. `defined(NAME)` can test an absent name.

| Flag | True when |
| --- | --- |
| `__WIN32__` | The target OS is Windows, either 32-bit or 64-bit. |
| `__UNIX__` | The target is in the Unix family, including Linux. |
| `__DEBUG__` | The effective cdt profile is debug. |
| `__RELEASE__` | The effective cdt profile is release. |

A Boolean option can be declared in the manifest or set by `--cfg NAME=true` or `--cfg NAME=false`. CLI declarations override the manifest and may introduce names. Names have the identifier syntax of this edition. Built-ins cannot be redefined. Conflicting CLI assignments for the same name are invalid. The compiler fixes these options before branch selection. Ordinary source constants and variables are resolved later.

```toml
[cfg]
TRACE = false
```

Flags refer to the output target and effective cdt profile, independently of the host or optimization of build tools. `--release` selects release. An explicit `-O` level changes optimization and does not by itself change the profile. Effective options are recorded in caches, Rust export, and verification.

A conditional selects the first true branch or its sole `#else`. Branch labels associate with the still-open `#if` at the same indentation. `#endif` closes the chain. Nested conditionals are allowed. A directive adds no indentation scope. Branches contribute complete statements, members, or module declarations appropriate to their position. Directives cannot interrupt an expression, multiline literal, or argument list. A selected empty branch can lead to an empty-body diagnostic when the grammar requires a body.

The scanner recognizes comments and strings before a directive marker. All branches participate in directive scanning and balancing. Only the active branch participates in ordinary parsing, name resolution, imports, and type checking. Inactive imports produce no source references in the active graph. Dependency declarations still obey the manifest's target and resolution rules.

```cdelta
func main() -> void:
	#if __WIN32__
	println("Windows")
	#elif __UNIX__ && (__DEBUG__ || TRACE)
	println("Unix with tracing")
	#else
	println("Other configuration")
	#endif
```

### Presence flags

`#define NAME 0` and `#define NAME 1` register a module-level directive flag on a single logical line. An active definition affects the rest of that file. `#if NAME` tests its Boolean value. `defined(NAME)` is true for a built-in flag, a configured option, or an earlier active, visible `#define`. A flag declared with `0` is present and false. A parameterized macro can be queried with `defined` but has no Boolean flag value of its own.

A flag does not create a C∆ variable or a public export. Definitions in inactive branches have no effect. The scanner rejects any duplicate among the flags, configured names, built-ins, and macro declarations visible at that point.

```cdelta
#define USE_X 1

#if defined(USE_X) || defined(USE_Y)
constexpr MODE: int = 1
#else
constexpr MODE: int = 0
#endif
```

### Parameterized expression macros

C∆ retains parameterized macros in recognition of C and C++. For statically evaluated typed calculations, prefer `constexpr func`. It has a checked signature, ordinary scope, and a required static result.

`#define NAME(parameter) = expression` defines a single-parameter expression macro at module level on one logical line. The symbol is in scope from that definition onward in its file. A conflicting binding is invalid. The argument's static type specializes each expansion and the resulting expression is checked as C∆. Free names resolve at the definition. A hygienic temporary evaluates the argument exactly once before the macro body, even if the body uses the argument zero or multiple times. Ownership, effects, and errors follow ordinary expression analysis. Calls to earlier macros are allowed. Recursive expansion and declaration macros are outside this mechanism.

```cdelta
#define SQUARE(x) = x ** 2

constexpr SIXTEEN: int = SQUARE(4)

func main() -> void:
	var base: int = 5
	println(SQUARE(base))
```

Expansion occurs at transpilation. The resulting calculation occurs at runtime unless required or proven safe to evaluate earlier. In a mandatory static context such as `constexpr`, the expanded expression must satisfy the static evaluation rules. Diagnostics can report definition, invocation, and argument spans. The compiler emits the selected and expanded program. Resource limits apply to evaluation. If mandatory constant evaluation cannot complete within its budget, it reports which limit was reached. Optional optimization keeps a valid runtime calculation in the same situation.

## 10. Standard library contracts

The library is linked according to use. Its names, results, effects, and ownership rules are part of the C∆ standard. The reference `std` implementation is a Rust library separate from cdt, built on Rust `std` and platform adapters. It can be built and tested independently and reused by different backends and compilers. Console, collections, text, mathematics, files, and time are the initial areas. Networking, threads, channels, and async are deferred.

| Module | Draft surface | Initial Rust implementation |
| --- | --- | --- |
| Prelude | `print`, `println`, `input`, `random`, `range`, `len` for `Range`, primitive types, and `Option` and `Result` constructors | `std::io`, primitives, compact integer ranges, random adapter |
| `std.text` | `parse_int`, `parse_float`, `split`, `trim`, UTF-8 views, decimal formatting | `str`, `String`, `FromStr` |
| `std.collections` | `Array`, `Slice`, `Dictionary`, and their iterators | `Vec`, slices, insertion-ordered map |
| `std.math` | `abs`, `sqrt`, checked and wrapping operations, and total comparison | Primitive operations and specialized helpers |
| `std.io` | Buffered readers and writers, bytes, typed I/O errors | `BufRead`, `Read`, `Write` |
| `std.fs` | `Path`, `read_text`, `write_text`, `read_bytes`, `open` | `std::path`, `std::fs` |
| `std.time` | `Duration`, `monotonic_now`, `wall_now`, `sleep` | `Duration`, `Instant`, `SystemTime` |
| `std.random` | `try_random` and a reproducible local generator | Random backend adapter |
| `std.schedule` | `every`, `pending`, `wait` | Monotonic interval timers |
| `std.watchsys` | `watch`, `poll`, `kind`, `path` | Filesystem metadata snapshots |
| `std.cli` | `run` and a typed `_app` | Native process arguments |

### Prelude and namespace imports

Only prelude names are in scope implicitly. `import std` and `import std.*` bind the standard library as the `std` namespace, so a call to `abs` is written `std.math.abs(value)`. `import std.math` and `import std.math.*` both give `math.abs(value)`. With `import std.math as m`, write `m.abs(value)`. An explicit member import such as `import std.math.abs` binds `abs` directly. A `.*` suffix retains the module namespace. The `as *` form is invalid for standard modules. Imports are local to the source file.

A namespace import has no runtime effect. In cdt, native signatures are resolved from a built-in catalog, and the Rust backend enables only the runtime modules referenced by emitted code. An operation lowered directly to primitive Rust, such as `math.abs`, needs no runtime math module. If the generated program references no C∆ runtime modules, it has no dependency on `cdelta-std`.

### Scheduling, file watches, and command-line apps

`schedule.every(seconds)` returns `Result[Schedule, ScheduleError]`. The interval is a positive, finite `int` or `float` in seconds, rounded to nanoseconds and bounded by the signed 64-bit nanosecond range. `schedule.pending(timer)` returns true once when a tick is due and advances the timer. `schedule.wait(timer)` blocks the calling thread until a tick is due and consumes that tick. A tick restarts the interval from the time it is consumed, so overdue ticks coalesce. Each timer has its own monotonic clock state. Programs run their jobs after a successful check or wait.

`watchsys.watch(path, recursive)` captures a baseline and returns `Result[Watcher, WatchError]`. Pass a `Path`, `str`, or `String` and optionally a Boolean recursion flag that defaults to false. A file can be watched before it exists. A directory includes its immediate entries and can include descendants. `watchsys.poll(watcher)` returns `Result[Array[WatchEvent], WatchError]` and advances the baseline on success. A changed path has kind `"created"`, `"modified"`, or `"deleted"` from `watchsys.kind(event)`. `watchsys.path(event)` returns the absolute path as a UTF-8 `String`. The watcher compares entry type, file size, and available modification timestamps and returns events in path order. Renames appear as deletion and creation. Polling observes snapshots, so transient changes between polls may be missed. Symbolic links are observed as entries. The poll operation performs no background work.

For calendar work, `schedule.planner()` creates an in-memory planner.
`schedule.planner("state.txt")` instead opens exclusive, persistent state.
Both return `Result[Planner, ScheduleError]`. A single supervised process
owns a planner. Register a nonempty unique job ID with one of these
operations.

| Operation | Trigger |
| --- | --- |
| `schedule.add_interval(planner, id, seconds)` | A positive integer interval on the planner's one-second wall clock |
| `schedule.add_once(planner, id, unix_seconds)` | A single UTC instant |
| `schedule.add_cron(planner, id, expression, zone)` | A calendar expression in UTC or an IANA zone, defaulting to UTC |

`schedule.timestamp("2027-01-03T08:30:00Z")` converts a UTC timestamp to
Unix seconds. Cron uses five numeric fields in the order minute, hour, day
of month, month, day of week. Fields support lists, inclusive ranges,
and positive steps. Sunday is 0 or 7. When both day fields are
restricted, either may match. When either field starts with `*`, both must
match. Calendar scheduling covers 1970 through 2100 with bundled,
versioned IANA transition data. `schedule.tz_version()` identifies the
data version. A missing local time is skipped. A repeated local time
fires only at its earlier UTC instant.

`schedule.next(planner)` waits and returns the due job ID as
`Result[Option[String], ScheduleError]`. It returns `None` if no
occurrences remain. `schedule.take(planner)` has the same result and
returns immediately. The application dispatches returned IDs. Use a
supervisor such as systemd to start and restart the process. The planner
coalesces overdue ticks. An in-memory planner starts from the current
time. A persistent planner can recover at most one missed occurrence
per unchanged job. It atomically checkpoints delivery before returning
the job ID, so checkpointing records delivery rather than completion of
the application's work.

`std.cli.run()` is called from `main` and uses the declarations of a
single non-generic `_app` in the same file. A regular `_app` is a
single typed command. For multiple commands, declare a parameterless
`_app` returning `void` with `cli.command("name", function,
"description")` declarations. The description is optional. Each
function's signature supplies its parameters. An option can add a short
alias, a help description, and an environment variable via
`cli.option("command", "parameter", "x", "description", "APP_VALUE")`.
Use an empty command name for a single typed command. The help and
environment arguments are optional. An empty alias leaves the long name
as the only spelling.

Required scalar parameters are positional. Scalars with static defaults
become named options. Names use hyphens in place of underscores. Types
include numbers, `bool`, text and payload-free enums. Supported
`Option[T]` parameters become optional flags with `None` when absent.
Supported `Array[T]` parameters accept repeated options in argument
order. Use `String` for text inside `Option` or `Array`. A Boolean
option by itself means true, and `--flag=false` selects false.
Value-taking options accept `--name value` or `--name=value`.
Short aliases accept `-x value` or `-x=value`. `--` ends option parsing.

`--config FILE` reads UTF-8 `name=value` entries. For a CLI with
subcommands, place entries under `[command]` sections. Blank lines and
lines starting with `#` are ignored, and surrounding whitespace is
trimmed. Repeat keys to supply an array. Values have no quoting or
expansion syntax. Explicit command-line options take precedence over
configured environment variables, then file values, then defaults.
For repeatable environment values, separate items with commas. A value
from a higher-priority source replaces the complete list from a
lower-priority source.

`--help` and `-h` show usage for the application or selected command
without running a handler. Invalid input returns 2. A successful `void`
handler returns 0, an `int` return supplies the status, and a
propagated error reports its message and returns 1. Use
`return cli.run()` in an `int`-returning `main`.

The three services use independent runtime modules. Generated projects enable only the modules referenced by emitted code.

### Shared implementation across backends

The library has one shared Rust core. The first cdt backend consumes it as a Rust dependency and can use direct typed calls and specialization where representations agree. Backends that do not emit Rust use a small, versioned C ABI facade that calls the same core. The facade is introduced in phases, starting with concrete services such as console I/O, files, buffers, and time. It is a compiler linking interface distinct from the C∆ source API.

A JIT backend can load or link the facade for its target and resolve its symbols before running generated code. Its library calls use the same portable operations as the Rust backend. The backend checks the target, ABI version, and required capabilities for compatibility. Artifacts record the C∆ standard, library version, and ABI version where applicable. An independent compiler can use the same facade without depending on cdt's internal formats. The Rust package, the language edition, and the facade ABI have separate versioning.

The facade uses the target C calling convention, scalars with defined representations, buffers with lengths, status codes, and opaque handles. Each operation defines the nullability, lifetime, and ownership of its buffers and handles. Memory and resources owned by the library are released through its matching operation. Errors cross as explicit statuses. Panics and exceptions must not propagate into another backend. Internal Rust representations such as `Vec`, `String`, and `Result` stay on the library side. Generic and low-level operations specialized by a backend can keep native representations under the same language contracts without routing each access through the facade.

Both access paths use a shared conformance corpus. The facade is an implementation capability. Closing the source standard does not require fixing a general binary ABI for C∆ types.

### libc providers

The core uses Rust `std` behind the C∆ API. When an operation needs or benefits from a libc function, a platform adapter can use the version available for the target. For example, `x86_64-unknown-linux-gnu` selects glibc and `x86_64-unknown-linux-musl` selects musl. Each binary is built and linked for its target libc. Headers, linker metadata, and libraries must match that target, including in cross-compilation.

When two providers implement a portable operation, both adapters preserve the same C∆ contract. They normalize representations, error codes, and observable effects, and share conformance cases wherever both targets are supported. A function specific to one libc is exposed as a platform capability. If a target lacks it, the operation reports unavailability through its diagnostic or API result contract. Native adapters and the facade remain subject to the FFI, diagnostic, and `--deny-unsafe` policies.

### Console, text, and files

`print(value)` and `println(value)` represent the argument and write to standard output. `println` adds LF. Both return `Result[void, IoError]` with `Ok()` for success. A write failure can leave partial output. The caller chooses to inspect, discard, or propagate the result with `?`.

An optional first argument selects the stream. `println(stderr, value)` writes to standard error. `stdout` explicitly selects the default stream. `print` accepts the same selectors and omits the newline.

`input(prompt, Type)` writes and flushes the prompt, reads one line, and returns `Result[Type, InputError]`. Its second argument is a type resolved at transpilation. `InputError` distinguishes malformed input, end of input, read failure, and prompt-write failure. Integer input and `parse_int` accept a decimal digit sequence with optional sign, trim surrounding whitespace, and check the range. `parse_int` returns `Result[int, ParseError]`.

`trim` and `split` borrow views of the original text. An explicit conversion to `String` can copy text to retain it beyond the lifetime of the origin. `len_bytes()` counts bytes and `len_chars()` counts Unicode scalars. Text has scalar iteration and checked byte ranges with UTF-8 boundaries. It has no general integer index. A function such as `format_decimal(value, decimals)` supplies explicit precision before interpolation.

`Path` preserves the target's native path representation, supports construction from text, and provides checked UTF-8 conversion. `read_text` returns `Result[String, FileError]` and distinguishes invalid UTF-8. `read_bytes` returns `Result[Array[u8], FileError]`. `open` returns an owned handle that closes when destroyed. `write_text` overwrites and can leave a partial write on failure after opening. Portable error categories can retain native detail. A future separate API may offer atomic replacement where supported.

### Collections

`Range` stores its start, stop, and step in constant space and iterates without allocating elements. Its `.start`, `.stop`, and `.step` properties are read-only. `len(r)` returns its length as `int`. Indexing is zero based, with negative indices counted from the end. `r[start:stop:step]` returns another lazy range. Its arguments are optional, indices are clamped to the sequence bounds, and a negative step defaults to starting at the last element and stopping before the first. An omitted stop on a negative slice differs from an explicit `-1`, which is translated relative to the end. A zero slice step uses the same error rule as a zero constructor step. If a length, position, or resulting slice property cannot fit in `int`, accessing or computing it is fatal. An out-of-bounds index is fatal.

`n in r` and `n not in r` test integer membership. `r.count(n)` returns `1` or `0`. `r.index(n)` returns the zero-based position or fails fatally when the value is absent. Two ranges are equal when they yield the same sequence, including all empty ranges and equivalent singletons. Membership, length, indexing, slicing, and equality use constant-space arithmetic.

On `str` and `String`, `len(value)` counts Unicode scalar values in linear time.

`Array[T]` stores contiguous elements. `len()` and checked element access take constant time. `push(value)` consumes an owned element in amortized constant time. `pop()` returns `Option[T]`. `reserve(n)` requests room for at least `n` more elements. Borrowed accesses constrain operations that can move elements. A fixed array stores its data inline and a slice borrows a contiguous region. A heterogeneous array can store an explicit enum or use `Array[Variant]`, which has dynamic packaging and checking costs.

`split_at(cut)` returns a result with two disjoint views on success. A cut in `[0, len]` splits a region into `[0, cut)` and `[cut, len)`. Both views inherit the original loan. Writable views require an exclusive origin and the compiler records their disjointness.

`Dictionary[K, V]` declares key and value types separately. The literal `{key: value}` uses contextual types and `{}` makes an empty dictionary of the annotated type. Keys in the initial edition can be integers, Booleans, owned text, and enums whose contents provide congruent equality and hashing. A key stays stable while stored. A value may be an enum or `Variant` for heterogeneity.

Iteration follows insertion order. Replacing a key preserves its position. Removing and reinserting it appends it. Literal entries evaluate left to right, and duplicates retain the first position and last value. A `str` can query a `String` key without an allocation for lookup.

| Operation | Contract |
| --- | --- |
| `dict[key]` | Reads the value and is fatal if absent. Borrowed access preserves the loan. |
| `dict[key] = value` | Inserts or replaces. |
| `dict[key] += value` | Updates an existing entry and is fatal if absent. |
| `key in dict` | Returns a Boolean membership test without mutation. |
| `dict.get(key)` | Returns absence, a copy, or a borrowed view as appropriate. |
| `dict.insert(key, value)` | Returns the previous value as `Option[V]`. |
| `dict.remove(key)` | Returns the removed value as `Option[V]`. |
| `dict.keys()`, `dict.values()`, `dict.items()` | Borrowed iterators in insertion order. Direct iteration yields keys. |

Mutating operations comply with loans held by views and iterators. Lookup and updates have expected constant cost under the table's hashing assumptions. A backend can keep ordered entries with a hash-to-position index, compare original keys on collision, and compact deletion gaps amortized. That layout is illustrative.

### Mathematics, time, and randomness

Checked integer operations such as `checked_pow`, `checked_shl`, and `checked_shr` return results. Checked shifts report an invalid width and otherwise preserve direct bit behavior. `trunc` rounds toward zero and `round` rounds to the nearest integer with ties away from zero. Both return a float of the input type. Explicit approximate conversions handle permitted loss separately from exact `convert`. Transcendental functions document precision by target. `monotonic_now()` measures durations, while `wall_now()` may move backwards with the system clock.

`std.time.sleep(seconds)` suspends the calling thread, using seconds as in Python. It accepts `int` or `float`, including fractional seconds with nanosecond rounding. A zero duration yields to the scheduler. Scheduling may delay the return beyond the requested duration. The function returns `Result[void, TimeError]`. Negative, non-finite, or out-of-range durations return `Err` without waiting. The maximum supported duration is the largest signed 64-bit nanosecond count. Sleeping is an observable effect.

`random` uniformly chooses one of its discrete possible values. Its built-in signatures have the following behavior.

| Call | Values |
| --- | --- |
| `random()`, `random(1)` | Integer 0 or 1. |
| `random(1.0)` | Floats from 0.0 through 1.0 on a grid of 0.0001. |
| `random(1, 15)` | Integers from 1 through 15. |
| `random(1.0, 15.0, 3)` | 1.0, 4.0, 7.0, 10.0, or 13.0. |

A single argument gives an upper bound with an implicit zero of the same type. Two arguments give equal-typed bounds. An optional third argument gives the step in interval units, including a fractional step for a floating range. Before sampling, do the following.

1. For floating arguments, round to four decimal places with ties away from zero. Use the shortest decimal that round-trips the input and represent it in integer units of 1/10000.
2. Swap reversed bounds, including an implicit zero paired with a negative argument.
3. Take the absolute value of the step. Replace zero with the type's default step, 1 for integers and 0.0001 for floats. Use widened arithmetic or equivalent logic for the full valid interval and sample count.
4. Choose an unbiased index from zero through `floor((max - min) / step)` and return `min + index * step`.

The upper bound is attainable only if it lies on the grid. Equal bounds return that value. Floating endpoints initially require magnitude below 2³⁹ after rounding so that grid points remain distinct in `float`. A float result is reconstructed from the scaled integer. Formatting controls the number of digits displayed.

`try_random(...)` returns `Result[T, RandomError]` for NaN, infinity, unrepresentable ranges, or failure to initialize randomness. `random` terminates on those failures. Both normalize arguments by the same rules. Calls consume runtime state. Transpilation neither samples them nor merges calls with identical arguments. A seeded generator can repeat results with the same pinned algorithm version.

## 11. Reference grammar

These productions describe the draft's syntactic structure. The expression, place, type, and pattern productions are completed by the lexical, precedence, visibility, and typing rules above. Annotated pattern bindings have the form `name ":" type`. Literal or presence tests that create no binding require no annotation. Call arguments use `[ name ":" ] expression`. The grammar receives tokens from the selected directive branch.

```ebnf
file          = { declaration | line | NL } EOF ;
line          = simple { ";" simple } [ ";" ] NL | compound ;
block         = NL INDENT line { line } DEDENT ;
simple        = variable | using_alias | expression | place assignment expression
              | "return" [ expression ] | "throw" expression
              | "break" | "continue" ;
assignment    = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**="
              | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
variable      = [ "inline" ] ( ( "var" | "const" | "constexpr" ) name ":" type
              | "auto" name ) "=" expression ;
compound      = "if" expression ":" block
                { "elif" expression ":" block } [ "else" ":" block ]
              | "while" expression ":" block
              | "for" ( pattern | name ) "in" expression ":" block
              | "try" ":" block ( typed_catch { typed_catch } [ catch_all ] | catch_all )
              | "match" expression ":" NL INDENT case { case } DEDENT
              | signature ":" block ;
typed_catch   = "catch" name ":" type ":" block ;
catch_all     = "catch" name ":" block ;
case          = "case" pattern [ "if" expression ] ":" block ;
declaration   = import | function | class | enumeration
              | "export" [ "inline" ] ( "const" | "constexpr" ) name ":" type "=" expression NL
              | "export" using_alias NL ;
import        = "import" name { "." name } [ "." "*" | "as" ( name | "*" ) ] NL ;
using_alias   = "using" name "." name { "." name } ;
function      = { annotation } [ "export" ] function_modifiers signature ":" block ;
annotation    = "@" ( "requires" | "ensures" ) "(" expression ")" NL ;
function_modifiers = [ "inline" ] [ "constexpr" ] ;
signature     = "func" name [ generics ] "(" [ parameters ] ")" "->" type ;
parameters    = function_param { "," function_param } [ "," variadic ] | variadic ;
function_param = parameter [ "=" expression ] ;
parameter     = name ":" type ;
variadic      = "..." name ":" type ;
generics      = "[" generic { "," generic } "]" ;
generic       = name [ ":" name { "+" name } ] ;
class         = [ "export" ] [ "abstract" | "static" ] "class" name [ "extends" name ]
                ":" NL INDENT class_body DEDENT ;
class_body    = member { member } { section } | section { section } ;
section       = visibility ":" NL member { member } ;
visibility    = "public" | "private" ;
member        = [ "inline" ] "var" name ":" type
                ( "=" expression ( NL | ":" accessors ) | ":" accessors )
              | [ "override" | "static" ] function_modifiers signature ":" block
              | "abstract" signature NL ;
enumeration   = [ "export" ] "enum" name ":" NL INDENT variant { variant } DEDENT ;
variant       = name [ "(" parameter { "," parameter } ")" ] NL ;
accessors     = links NL
              | NL INDENT ( getter [ setter ] | setter [ getter ] | links NL ) DEDENT ;
links         = "get" "=" name [ "," "set" "=" name ]
              | "set" "=" name [ "," "get" "=" name ] ;
getter        = "get" ":" block ;
setter        = "set" "(" name ")" ":" block ;
```

## 12. cdt command-line interface

This section specifies the planned cdt interface. The compilation host tested initially is Linux. Target flags and edition rules still distinguish targets whose native testing is planned for later.

`cdt [options] [input]` compiles a file or manifest-selected package. With no input, it searches the current directory and then its ancestors for `cdt.toml`. A regular invocation uses debug unless release is selected.

| Option | Behavior |
| --- | --- |
| `--script` | Wrap top-level statements in a generated entry point. |
| `-std=YEAR` | Select a supported four-digit standard for the entry package. |
| `--target triple` | Select a supported output target and its toolchain. |
| `--cfg NAME=true` or `--cfg NAME=false` | Override the directive option for this build. |
| `-o path` | Set the executable path or, with `-R`, the exported Rust project directory. |
| `-O0` | Disable optional cdt optimization passes and use the explicit zero optimization setting. |
| `-O`, `-O1` | Enable local simplification and basic Rust optimization. |
| `-O2` | Add bounded partial evaluation and applicable range analysis. |
| `-O3` | Favor execution speed with a larger evaluation budget and Rust optimization. |
| `-Os`, `-Oz` | Favor size using the corresponding Rust optimization modes. |
| `--release` | Select the release profile and default to `-O3`. An explicit optimization option overrides that default. |
| `--check-level=1`, `2`, `3` | Select the [translation validation cost](translation-validation.md) independently of the source analysis. |
| `--exact-float` | Require exact modeled arithmetic under ultra. |
| `--check-llvm`, `--check-binary` | Optional native compiler and post-link consistency checks. |
| `-fanalyze` | Analyze paths, memory and loop summaries. Report replayed counterexamples as warnings. |
| `-fanalyze-ultra` | Enable contracts and require Z3 4.8.12 proofs of modeled safety and termination before emission. Unsupported or unresolved obligations block compilation. |
| `-Wall`, `-Wextra` | Enable logic warnings and additional risk diagnostics. |
| `-Werror`, `-w` | Promote enabled warnings or suppress ordinary warnings. |
| `-Wname`, `-Wno-name`, `-Werror=name`, `-Wno-error=name` | Configure one [warning category](static-analysis.md). |
| `--locked` | Require the selected resolution to already be represented by the appropriate lockfiles. |
| `-R` | Emit a buildable Rust project with manifest, sources, adapters, and source map, then stop. |
| `-verbose-rust` | With `-R`, include source locations with the corresponding original source lines, lowering decisions, inferred shared storage, and meaningful simplifications. |
| `--deny-unsafe` | Reject detected unsafe code and incomplete inspection under the policy below. |
| `--verify=kani` | Invoke the optional Kani extension and report evidence and limits. |
| `--verify-ir NAME` | Use Kani to compare a supported scalar IR function with its hosted Rust translation. |
| `--contracts` | Enable the optional runtime and verification contract extension. |
| `--export-lean[=direct]` | Emit Lean definitions and contract theorems from supported typed IR. |
| `--export-lean=aeneas` | Extract Lean definitions from the hosted verification Rust using optional Charon and Aeneas. |
| `--verify-opt NAME` | Validate the selected optimized translation against the original using Kani. Defaults to `-O3`. |

`-R` applies semantic checks and FFI policy before export and may resolve dependency signatures. The exported project protects its files against accidental overwrite. Verbose annotations have no effect on the program. Without `-R`, Rust can be generated in a working directory and retained when requested for diagnosis.

Human-readable diagnostics go to stderr. Machine-readable diagnostics include code, severity, source range, and optional related locations and fixes. cdt exits with zero for success, 1 for compilation, link, or check failure, and 2 for invalid CLI use. These are compiler statuses. A generated executable has its own entry-point status rules.

The [verification guide](verification.md) describes the optional flags,
supported verifier versions, evidence format, and verified subsets.

## 13. Foreign interfaces and trust boundary

The [cdt interoperability guide](interop.md) describes the subset available in the current Linux implementation.

Dependency declarations select origin, version, supported targets, and build or linker needs. A foreign symbol needs a validated call and resource contract. That contract can come from the Rust type system and compiler-checked metadata or from a registered adapter. It covers ownership, nullability, lifetimes, aliasing, thread restrictions, valid inputs, minimum sizes, error translation, and resource release where applicable.

### Rust crates

cdt aims to let users add an ordinary Rust crate, import its public symbols and call its supported APIs entirely from C∆. The entry points are `cdt add --rust package` or `cargo add package` against a persistent Cargo manifest selected by the C∆ project. Both feed Cargo's package, alias and feature resolution. Generated export manifests remain build output. A project can use dependency versions, feature flags, and Cargo's lockfile and vendoring mechanisms with either entry point.

Import a public symbol with `import rust.alias.symbol`. cdt discovers public, reachable signatures for the resolved package graph, features and target, including public re-exports. It translates supported scalars, enums, known aggregates, references, slices, and return types, and emits direct calls checked by Rust against that exact dependency. Public structs with private representation can be exposed as opaque owned values with Rust-managed destruction and callable supported methods. The automatic path requires no crate-specific registration or handwritten C∆ bindings.

For example, the following program uses a constructor returning `Result` and a method borrowing `str` after `cdt add --rust regex`.

```cdelta
import rust.regex.Regex

func main() -> void:
	auto pattern = Regex.new("[0-9]+")?
	println(pattern.is_match("C∆ 2027"))
```

Default to automatic imports when the call can be checked without weakening ownership or type guarantees. Broaden coverage in stages to generic instantiations with resolvable bounds, methods on common trait-backed types, and additional borrowed returns. If a signature cannot be imported, report the exact symbol and the unsupported type, lifetime, trait, macro, or safety requirement. Other compatible exports of the same crate remain usable. Higher-ranked lifetimes, unresolved associated types, self-referential values and macro interfaces may require an adapter until a sound automatic mapping is available. Discovery mechanisms that consume unstable rustc or rustdoc data are isolated behind versioned tooling.

Passing an owned Rust `String` transfers it; `&str` and `&[T]` borrow for the call. A returned borrow needs a documented identifiable origin. A foreign-owned Rust type can be exposed behind an opaque handle with destruction and methods. Generic adapters may choose a concrete instantiation, and adaptable `Option` and `Result` retain their structure. Crate-specific errors can map to declared C∆ errors.

```toml
[dependencies.rust.json]
package = "serde_json"
version = "1"
adapter = "bindings/json.toml"
```

```toml
[exports.parse_int]
signature = "func parse_int(text: str) -> Result[int, JsonError]"
rust = "json_adapter::parse_int"
adapter_source = "json_adapter.rs"

[types.JsonError]
rust = "json_adapter::JsonError"
variants = ["InvalidNumber"]
```

In the proposed manifest-based Rust adapter format, source paths are relative to the adapter manifest. The Rust function can call `serde_json::from_str::<i64>` and map its error to the exposed variant. The exported Rust manifest preserves Cargo dependency configuration, adapters, and the relevant lockfile. Calling a safe Rust API may require no emitted unsafe block, but its dependency, proc macros, and build scripts remain part of the trust boundary. A registered unsafe API needs a checkable adapter contract and remains subject to unsafe policy. The manifest-based Rust adapter format below describes a future registry. A Rust facade crate can provide compatible entry points today.

### C headers, linking, and ownership

C import paths use `c.alias.symbol`. C discovery is best-effort. The native toolchain resolves headers with the target, defines, and include configuration matching the library. Those declarations determine ABI and layout. cdt can automate compatible calls when it can validate enough information from the declarations and recognized annotations. Where ownership, lifetime or behavior remains ambiguous, the user supplies a contract or adapter. The backend may use bindgen to generate Rust declarations and emits Rust calls with the appropriate ABI.

| C construct | C∆ exposure |
| --- | --- |
| Known-width scalar | Compatible C∆ type with checked conversion when needed. |
| Aggregate by value | Verified size, alignment, and field offsets where appropriate. |
| Buffer pointer with length | Checked slice when alignment, bounds, borrowing, and lifetime are known. |
| NUL-terminated string | Explicit encoding and lifetime with embedded-NUL checks when building the C string. |
| Owned opaque pointer | Handle using the registered destructor exactly once. |
| Return code and output parameter | Translate the status and use the output value only on the documented success path. |
| Retained callback, variadic C function, union, or complex macro | Adapter with an explicit protocol or an unsupported-operation diagnostic. |

Names and annotations such as `const`, nullability, or buffer-length pairs can guide inference but do not by themselves establish retention, aliasing, or ownership. Where a needed obligation remains unknown, cdt asks for an adapter contract and identifies the symbol. Retained callbacks require explicit lifetime and thread affinity. Handle movement and cleanup respect affinity and dependencies, such as a texture that must be released before its window context. A resource requiring unique destruction is ineligible for automatic shared ownership.

Local native dependencies may declare `headers`, `include_dirs`, `sources`, link names, and library paths. `pkg_config`, `pkg_config_dirs`, and `pkg_config_static` can select an alternative metadata provider. Paths in the project manifest are relative to `cdt.toml`. Cross-builds use target, rather than host, headers and metadata. The contract covers library and preprocessor definitions together. A wrapper checks detectable errors and localizes the privileged operation in the Rust output.

```toml
[dependencies.c.text_c]
headers = ["string.h"]
link = []
adapter = "bindings/text_c.toml"
```

```toml
[exports.byte_len]
symbol = "strlen"
signature = "func byte_len(text: str) -> Result[usize, CStringError]"
arguments = [{ name = "text", representation = "utf8_cstr", ownership = "borrowed_for_call" }]
returns = { representation = "size_t" }

[types.CStringError]
variants = ["EmbeddedNul"]
```

The example resolves the C runtime's symbol through the target toolchain. The wrapper rejects embedded NUL, keeps the converted buffer alive throughout the call, and checks that the target's `size_t` maps to the exposed width. Conversion can allocate when no valid C string already exists.

### C++ and official bindings

The initial C++ route is an adapter compiled as C++ that exposes `extern "C"` functions, opaque handles, and C-layout buffers. The adapter contains constructors, destructors, and C++ exception translation. C++ exceptions do not cross the C boundary. Standard library objects, RTTI, mangled names, templates, and compiler-dependent layouts remain on the C++ side. Prebuilt C++ dependencies require compatible platform, architecture, compiler, C runtime, standard library, and link settings. A later binding generator may handle a bounded C++ subset.

An official binding can ship in cdt's catalog using the same versioned schema as local adapters. cdt 0.12 ships a built-in Linux binding for `c.libc.strlen`. A catalog entry provides signatures, contracts, bridges when needed, supported native versions, and target link providers. Record its selected version, target, and native version in the resolution. Check that the library and headers match its contract. A local adapter remains available for a library or version outside the catalog. Official bindings still trigger FFI diagnostics and unsafe policy.

For example, a project may vendor raylib source, build and install it locally using its CMake project, and resolve the target's `raylib.pc` through the package's C provider. A small bridge can expose opening, drawing, close detection, and cleanup. It can group a frame between `BeginDrawing` and `EndDrawing`, enforce main-thread use and lifetime, and keep a dedicated owned copy of the window title because raylib 5.5 retains it. The caller can hold the native library external to the Rust workspace while compiling bridge source as part of the target build. [raylib 5.5 source](https://github.com/raysan5/raylib/blob/5.5/src/rcore.c#L604)

### Unsafe diagnostics

C∆ has no source construct for user-defined unsafe code. In normal mode, cdt warns about emitted unsafe operations, including relevant blocks, declarations, traits, or functions and linked native code. Record the source range, foreign symbol and ABI, adapter obligation and validation, and emitted location. Related operations may be grouped, with detailed output identifying individual blocks.

`--deny-unsafe` checks generated Rust, adapters, direct and transitive resolved dependencies, host artifacts, proc macros, and Cargo build scripts. It checks available sources and active expansions for the chosen features and target. Detected unsafe use counts even behind a safe API or in code later removed by optimization. The driver must account for Cargo's dependency lint caps or inspect through an equivalent dedicated check. Native dependencies, opaque binaries, hidden build output, and other required artifacts that cannot be inspected produce a rejection explaining the missing evidence. The policy also applies to checking, Rust export, and the verifier. Export may run preparatory checks without linking.

The compiler, Rust standard library distribution, and system toolchain are the trusted base. Inspection evidence identifies the tools, versions, features, targets, and artifacts examined. Normal FFI correctness depends on declared foreign contracts. This inspection and wrapper validation do not prove general memory, aliasing, or concurrency properties of third-party native code.

## 14. Implementation notes for the Rust backend

The driver selects edition, target, profile, and directives before parsing. The lexer preserves spans and trivia, and the parser uses a structural grammar with precedence parsing and recovery at line, block, and delimiter boundaries. Resolution binds imports, `using` aliases, exports, overloads, and signatures. Semantic analysis produces typed HIR, applies the ownership and error rules, and lowers to a backend-independent IR with explicit places, borrowing, moves, calls, error exits, fatal exits, and destruction. The frontend and IR do not depend on Rust's AST, types, or lifetimes.

The IR identifies standard library operations by their C∆ contracts. The Rust backend can use the typed API of the shared library, while a future backend such as a JIT can resolve the applicable C ABI entry points. Runtime resolution includes the selected library version and required capabilities.

The Rust backend preserves recoverable source ranges and reconstructs structured control. It emits lifetimes and scopes implementing loans already checked by the frontend, and uses safe references and slices where possible. It respects evaluation order when a Rust surface operator would reorder effects. For example, it emits separate read, evaluate, and write operations for a compound assignment, checks a shift count before narrowing it, and returns zero for signed-minimum remainder by `-1` without invoking a failing Rust remainder. In a supported environment, rejection of emitted Rust for a conforming C∆ program is a cdt defect. A missing dependency, unavailable toolchain, or incompatible ABI is reported at its actual boundary.

The required `constexpr` evaluation runs before Rust emission, including at `-O0`. Rust code contains resolved results, with no pending `constexpr` calls. Folding ordinary `const` initializers is an optional optimization. Keep runtime initialization wherever preserving behavior requires it. Record `inline` separately as a hint that can influence cdt or Rust inlining without imposing a particular emitted code shape.

Optimization uses target-aware constant propagation, checked partial evaluation, range analysis, unreachable blocks, and dead computations. It preserves termination, observable effects and their order, checked failures, error flow, and destructor behavior. Known loops may be evaluated with step, memory, and recursion limits. An effect-free loop with unknown termination remains. Ranges can eliminate redundant checks or expose safe slices to Rust optimization. Known concrete receivers can permit devirtualization. Foreign calls, I/O, randomness, and clock reads remain effectful. Floating computations require a model of target rounding, signed zero, and NaN behavior before folding. Machine-level register allocation, instruction selection, and vectorization remain the backend toolchain's job.

cdt 0.10 applies checked integer, Boolean, and text simplification from `-O1`. `-O2`, `-O3`, `-Os`, and `-Oz` also evaluate scalar loops with a 4096-step budget per evaluation attempt and use proven fixed-array index ranges to simplify checked addressing. Each visited statement and each loop iteration consumes a step, including nested work. Failed or exhausted evaluation retains the runtime loop. The budget limits this cdt optimization; it imposes no runtime limit on C∆ loops. Floating-point arithmetic and external effects are left to runtime or the Rust optimizer.

A deterministic sum of the integers 0 through 9 can fold to a single attempted stdout write of 45. The optimizer still preserves the write, newline, and whether its result is inspected. Every transformation is qualified against the same behavior in `-O0`. Measurements distinguish runtime, code size, and compilation cost. Release speed uses Rust optimization and may use Thin LTO. Size modes can measure `s` versus `z`, LTO, and stripping. Symbols, static linking, and target-native CPU flags are explicit distribution choices. Rust panic strategy must not change the required ordinary cleanup of C∆ typed errors. A Rust adapter that catches panics needs a compatible profile.

Build keys contain the cdt and toolchain versions, source content, effective package editions, target, profile, options, manifests, locks, and adapter inputs. With identical inputs and toolchain, cdt emits identical Rust and makes identical optimization decisions. Binary byte identity is a separate linker-dependent property. The pinned stable Rust toolchain is also the reference for compiling generated Rust. Rust and Cargo are mandatory, and all third-party Rust dependencies of cdt itself are vendored under the repository rules. Program dependencies resolve according to their own manifests. See [repository rules](../AGENT.md) and [implementation milestones](../ROADMAP.md).

## 15. Optional formal verification

Formal verification is a cdt extension. The language standard defines execution semantics. A verifier result covers the selected translation, checker, configured limits, and assumptions of the harness.

The backend emits ordinary typed Rust functions, loops, enums, slices, and branches. A verification profile retains names and locations and limits expansions or optional evaluation that obscure analysis. It shares basic lowering of arithmetic, indices, conversions, and errors with ordinary builds, and adds harnesses and metadata. Checking a debug translation and executing a different optimized translation requires evidence about their relation, including differential testing.

`cdt --verify=kani` tries a supported Kani version with Rust harnesses and reports checked properties, counterexamples, exhausted bounds, unsupported constructs, and modeled dependencies. An unavailable verifier has an explicit failed or inconclusive result. Record the version, edition, target, profile, domain, assumptions, and bounds. Remap counterexamples to C∆ locations where possible. The first corpus focuses on pure functions with finite symbolic inputs, value invariants, index checks, and checked arithmetic.

```rust
pub fn checked_index(index: usize, len: usize) -> Option<usize> {
    if index < len { Some(index) } else { None }
}

#[cfg(kani)]
#[kani::proof]
fn checked_index_respects_bounds() {
    let index: usize = kani::any();
    let len: usize = kani::any();
    match checked_index(index, len) {
        Some(i) => {
            assert_eq!(i, index);
            assert!(i < len);
        }
        None => assert!(index >= len),
    }
}
```

Harnesses with loops document and check their unwind bounds. Preconditions can constrain symbolic inputs when the domain is reported. The caller's obligation to establish a precondition is checked separately. A foreign test double weakens the assertion to the assumed contract of the double.

With the optional contract extension enabled, `@requires` and `@ensures` express pure predicates. `result` denotes a normal return value. Runtime checks apply before entering the body and at each normal return, respectively. A failed check is fatal in every profile and typed errors follow their separate path. A proved predicate check may be removed. Predicates cannot mutate state, invoke FFI, or read the clock. The frontend diagnoses these annotations when the extension is disabled.

```cdelta
@requires(x >= 0)
@ensures(result >= x)
func maximum(x: int, y: int) -> int:
	if x > y:
		return x
	return y
```

Function contracts admit concrete `int`, `bool`, `str`, `String`, fixed and dynamic arrays of integers or Booleans, and plain classes with stored integer or Boolean fields. Postconditions refer to parameter entry values. Only normal returns supply `result`. Field reads obey visibility rules. Predicates may use length and checked indexing. Implicit method calls and accessors are rejected.

Place one or more `@invariant(predicate)` lines immediately before `while` or `for`. A predicate refers to the enclosing scope. Check it before loop setup, on each body entry, on normal completion of an iteration or `continue`, and after normal exit or `break`. Early function returns and propagated errors bypass the exit check. The verifier retains these assertions under bounded unwinding.

Automatic Kani harnesses assume only the checked function's own preconditions and check calls within it. cdt also follows resolved calls backwards to unannotated callers and the application entry. A manual harness file replaces this selection. The [verification guide](verification.md) specifies input bounds and model limitations.

The experimental `--verify-ir NAME` mode compares scalar returns of an independent interpretation of typed IR with the emitted hosted Rust function at `-O0`. It checks arithmetic ranges and comparison reachability under the selected domain. This evidence excludes optimizer transformations and native code.

The experimental direct exporter models pure acyclic functions, branches, scalar records and checked integer arithmetic including multiplication. Only a separate Lean check establishes the generated theorem under its hypotheses. The optional Aeneas route extracts definitions from Rust and requires separate proof statements. Optimizer validation compares one deterministic function before and after cdt optimization under the same inputs and bounds. Shared backend errors, downstream optimization and machine code remain outside this check.

- [Kani documentation](https://model-checking.github.io/kani/)
- [Aeneas](https://github.com/AeneasVerif/aeneas)

## Portable library surface

The standard modules `std.console`, `std.text`, `std.math`, `std.fs`,
`std.time`, and `std.random` export their corresponding operations.
Console output, console input, and `random` are available in the prelude. Other module functions require a namespace or member import.

- `input(prompt, Type)` supports integers, floats, `bool`, and owned `String`.
  It drops the line terminator from text input. Numeric input and parsing reject non-finite floating values.
- `starts_with(text, prefix)` and `ends_with(text, suffix)` compare UTF-8 text.
  `find(text, part)` returns `Option[int]` with the first UTF-8 **byte offset**.
  An empty needle has offset zero. `split(text, separator)` yields borrowed UTF-8 segments.
- `Path.new(text)` constructs a native path from UTF-8. File functions accept a
  `Path`, `str`, or `String`. `exists(path)` returns `Result[bool, FileError]`.
  Absence returns `Ok(false)`. A failed lookup such as a permissions error returns `Err`.
- `open(path, mode)` accepts `"r"`, `"w"`, `"a"`, and `"r+"`.
  An open `File` owns its handle. `file.read(limit)` returns up to `limit`
  bytes, with an empty array at end of file. `file.write(bytes)` writes the
  full buffer or reports an error, and returns the byte count on success.
- `abs`, `min`, `max`, and `clamp` preserve the numeric type.
  `sqrt`, `round`, and `trunc` operate on floats. Integer `checked_add`,
  `checked_mul`, and `checked_div` return `Result[T, MathError]`.
- `monotonic_now()` returns process-relative nanoseconds as `int`.
  `wall_now()` returns signed Unix nanoseconds as `int`.
- `Rng.seeded(seed: u64)` uses SplitMix64. Its `.random` and
  `.try_random` methods follow the same interval and error rules as the
  corresponding module functions, with independent state. Prelude randomness initializes
  its state lazily from the operating system.

## Concurrency

On the hosted runtime, `import std.thread` provides
`thread.spawn(worker, arguments...)` and `thread.join(handle)`. The worker
is a named synchronous function with fixed arity. Its arguments evaluate on
the caller before the native thread begins. Owned arguments move into that
thread. Numeric values, booleans, ranges, owned strings, and arrays of eligible
elements can cross the boundary. Worker results are `void` or eligible scalar
values. Borrowed strings, references, and shared mutable objects are rejected.
Rust also verifies the thread boundary when building the generated program.

A handle has one owner. Joining consumes it, waits, and returns the worker
result. A typed worker error propagates from `join` and can be caught by the
caller. Dropping an unjoined handle waits for completion and discards the
result, including any typed worker error. The implementation uses native
Rust threads. Failure to create the thread is a fatal runtime error.

Declare a free coroutine using `async func` and call another coroutine
inside it with `await work(...)`. For the ordinary synchronous `main`, call
`task.run(work(...))` after `import std.task`. The operand of either operation
is a direct async call. The executor polls on the calling thread, parks when a
future is pending, and resumes on wake. `await task.yield_now()` provides a
cooperative suspension point. Awaiting and running propagate typed errors under
the ordinary call rules. Standard synchronous I/O and thread joins still block
the calling thread. There is no implicit spawning or detached execution.

## Runtime profiles

The hosted runtime is the default. On Linux x86-64 GNU, `--runtime=libc`
emits a Rust `no_std` program using the system C library for platform I/O,
allocation and startup. `--runtime=bare` emits a Rust `no_std` program with
a Linux entry point, direct kernel syscalls, and no dynamic interpreter or
C library. Both profiles accept the same prelude calls and reject standard
module imports, including imports in source dependencies. `-R` exports a
standalone Cargo project for the chosen runtime. `--deny-unsafe` requires
the hosted runtime because the minimal profiles contain a platform ABI
boundary.

Small deterministic output lowers to bytes with lengths known at compile
time. Dynamic input checks UTF-8, numeric ranges and the requested type.
Dynamic output retains the ordinary typed formatting rules. The minimal
runtime may batch discarded writes to stdout inside loops. It flushes before
an input prompt, a checked write, a write to stderr, or program exit.
Platform writes handle interruptions and short writes. Dynamic floating
power and remainder use a vendored `no_std` math implementation in the
minimal profiles. A size-focused build that never needs it has no such
dependency.

### Nested array implementation note

cdt supports explicitly typed two-dimensional dynamic arrays of numeric and
Boolean values, for example `var grid: Array[Array[int]] = [[1,2], [3,4]]`.
Indices are checked independently against the outer length and selected
row length. Direct cell reads avoid copying the row. Materializing an
owned row by value clones it. General arbitrary nesting and compound
mutation through an indexed row are outside this initial implementation.
