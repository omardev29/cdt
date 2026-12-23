import Init

/- A small checked expression language and its lowering to guarded Rust
   operations. Integers encode booleans as 0 and 1. 'none' is a fatal
   arithmetic fault, never a recoverable error. -/
namespace Cdelta.Generator
abbrev Env := Nat → Int
def fits (x : Int) : Prop := -9223372036854775808 ≤ x ∧ x ≤ 9223372036854775807
def check (x : Int) : Option Int :=
  if -9223372036854775808 ≤ x ∧ x ≤ 9223372036854775807 then some x else none
inductive Op where
  | add | sub | mul | div | rem | eq | ne | lt | le | gt | ge

def primitive (op : Op) (x y : Int) : Option Int :=
  match op with
  | .add => some (x+y)
  | .sub => some (x-y)
  | .mul => some (x*y)
  | .div => if y = 0 then none else some (x.tdiv y)
  | .rem => if y = 0 then none else some (x.tmod y)
  | .eq => some (if x = y then 1 else 0)
  | .ne => some (if x = y then 0 else 1)
  | .lt => some (if x < y then 1 else 0)
  | .le => some (if x ≤ y then 1 else 0)
  | .gt => some (if x > y then 1 else 0)
  | .ge => some (if x ≥ y then 1 else 0)

inductive Src where
  | lit (n : Int)
  | arg (i : Nat)
  | bin (op : Op) (a b : Src)
  | branch (c a b : Src)

def binary (op : Op) (a b : Option Int) : Option Int := do
  let x ← a
  let y ← b
  primitive op x y
def choose (c a b : Option Int) : Option Int := do
  let v ← c
  if v = 0 then b else a

def eval (ρ : Env) : Src → Option Int
  | .lit n => check n
  | .arg i => check (ρ i)
  | .bin op a b => (binary op (eval ρ a) (eval ρ b)).bind check
  | .branch c a b => choose (eval ρ c) (eval ρ a) (eval ρ b)

inductive Target where
  | constant (n : Int)
  | read (i : Nat)
  | raw (op : Op) (a b : Target)
  | guard (e : Target)
  | ite (c a b : Target)

def run (ρ : Env) : Target → Option Int
  | .constant n => some n
  | .read i => some (ρ i)
  | .raw op a b => binary op (run ρ a) (run ρ b)
  | .guard e => (run ρ e).bind check
  | .ite c a b => choose (run ρ c) (run ρ a) (run ρ b)

def lower : Src → Target
  | .lit n => .guard (.constant n)
  | .arg i => .guard (.read i)
  | .bin op a b => .guard (.raw op (lower a) (lower b))
  | .branch c a b => .ite (lower c) (lower a) (lower b)

theorem lowering (ρ : Env) (e : Src) : run ρ (lower e) = eval ρ e := by
  induction e <;> simp_all [lower, run, eval]

theorem check_ok {x y : Int} (h : check x = some y) : check y = some y := by
  unfold check at h
  split at h
  · cases h
    simp [check, *]
  · contradiction

def foldBin (op : Op) (a b : Src) : Src :=
  match a, b with
  | .lit x, .lit y =>
    match binary op (check x) (check y) with
    | some z => .lit z
    | none => .bin op a b
  | _, _ => .bin op a b

theorem foldBin_ok (ρ : Env) (op : Op) (a b : Src) :
    eval ρ (foldBin op a b) = eval ρ (.bin op a b) := by
  cases a <;> cases b <;> try rfl
  case lit.lit x y =>
    cases h : binary op (check x) (check y) <;> simp [foldBin, eval, h]

def select (c a b : Src) : Src :=
  match c with
  | .lit x => match check x with
    | some n => if n = 0 then b else a
    | none => .branch c a b
  | _ => .branch c a b

theorem select_ok (ρ : Env) (c a b : Src) :
    eval ρ (select c a b) = eval ρ (.branch c a b) := by
  cases c <;> try rfl
  case lit x =>
    cases h : check x with
    | none => simp [select, h]
    | some n => by_cases hn : n = 0 <;> simp [select, eval, choose, h, hn]

def optimize : Src → Src
  | .bin op a b => foldBin op (optimize a) (optimize b)
  | .branch c a b => select (optimize c) (optimize a) (optimize b)
  | e => e

theorem optimize_ok (ρ : Env) (e : Src) : eval ρ (optimize e) = eval ρ e := by
  induction e <;> simp_all [optimize, foldBin_ok, select_ok, eval]

theorem generate (ρ : Env) (e : Src) : run ρ (lower (optimize e)) = eval ρ e := by
  rw [lowering, optimize_ok]

-- An effect may be erased only with evidence of a successful silent evaluation.
structure Observation (α ε : Type) where
  events : List String
  result : Except ε α

def sequence {α β ε} (x : Observation α ε) (k : α → Observation β ε) : Observation β ε :=
  match x.result with
  | .error e => ⟨x.events, .error e⟩
  | .ok v => ⟨x.events ++ (k v).events, (k v).result⟩

theorem erase_unused {α β ε} (v : α) (next : Observation β ε) :
    sequence ⟨[], .ok v⟩ (fun _ => next) = next := by simp [sequence]

theorem preserve_error {α β ε} (e : ε) (t : List String) (k : α → Observation β ε) :
    sequence ⟨t, .error e⟩ k = ⟨t, .error e⟩ := rfl

-- Adjacent independent steps commute on a product of isolated worker states.
theorem commute {α β} (f : α → α) (g : β → β) (p : α × β) :
    Prod.map f id (Prod.map id g p) = Prod.map id g (Prod.map f id p) := rfl
end Cdelta.Generator

namespace Cdelta.Generator
-- Specialization of a bounded pure loop. None represents failure or
-- exhausted fuel. Simulation may replace the loop only on success.
def execute {σ : Type} (test : σ → Bool) (step : σ → Option σ) : Nat → σ → Option σ
  | 0, s => if test s then none else some s
  | n+1, s => if test s then (step s).bind (execute test step n) else some s

theorem simulation {σ : Type} (test : σ → Bool) (step : σ → Option σ)
    (n extra : Nat) (s t : σ) (h : execute test step n s = some t) :
    execute test step (extra+n) s = some t := by
  induction n generalizing s with
  | zero =>
    cases ht : test s
    · cases extra <;> simp [execute, ht] at h ⊢ <;> assumption
    · simp [execute, ht] at h
  | succ n ih =>
    rw [← Nat.add_assoc]
    cases ht : test s
    · simp [execute, ht] at h ⊢
      assumption
    · cases hs : step s with
      | none => simp [execute, ht, hs] at h
      | some v =>
        simp [execute, ht, hs] at h ⊢
        exact ih v h

theorem index_elision {α} (xs : List α) (i : Nat) (h : i < xs.length) :
    xs[i]? = some xs[i] := by simp [h]

-- Constant propagation for a single binding, including shadow-free
-- substitution through branches that need not execute.
def subst (k : Nat) (v : Int) : Src → Src
  | .lit n => .lit n
  | .arg i => if i = k then .lit v else .arg i
  | .bin op a b => .bin op (subst k v a) (subst k v b)
  | .branch c a b => .branch (subst k v c) (subst k v a) (subst k v b)

theorem propagate (ρ : Env) (k : Nat) (v : Int) (e : Src) :
    eval ρ (subst k v e) = eval (fun i => if i = k then v else ρ i) e := by
  induction e with
  | arg i => by_cases h : i = k <;> simp [eval, subst, h]
  | _ => simp_all [eval, subst]

-- Each enabled event adds its identity to the completed set. Membership
-- of the predecessor list encodes local order, spawn and join edges.
structure Event where
  key : Nat
  deps : List Nat
  write : String

inductive Trace : List Event → List Nat → List String → Prop where
  | done {g seen} : (∀ e ∈ g, e.key ∈ seen) → Trace g seen []
  | next {g seen t} (e : Event) : e ∈ g → e.key ∉ seen →
      (∀ k ∈ e.deps, k ∈ seen) → Trace g (e.key :: seen) t → Trace g seen (e.write :: t)

-- Extra synchronization is a refinement if it preserves every event
-- identity and label and only adds prerequisites.
theorem refine (a b : List Event)
    (same : ∀ e ∈ a, ∃ f ∈ b, f.key = e.key)
    (stronger : ∀ f ∈ b, ∃ e ∈ a, e.key = f.key ∧ e.write = f.write ∧
        ∀ k ∈ e.deps, k ∈ f.deps)
    (seen : List Nat) (t : List String) (h : Trace b seen t) :
    Trace a seen t := by
  induction h with
  | done all =>
    apply Trace.done
    intro e he
    obtain ⟨f,hf,hk⟩ := same e he
    rw [← hk]
    exact all f hf
  | next f hf fresh ready _ ih =>
    obtain ⟨e,he,hk,hw,hd⟩ := stronger f hf
    rw [← hw]
    apply Trace.next e he
    · rw [hk]; exact fresh
    · exact fun k h => ready k (hd k h)
    · rw [hk]; exact ih
end Cdelta.Generator

namespace Cdelta.Generator
-- Imperative control flow shared by both expression machines.
-- Variables have already been resolved to distinct slots by the frontend.
inductive Code (α : Type) where
  | skip
  | store (k : Nat) (e : α)
  | ret (e : α)
  | seq (a b : Code α)
  | cond (c : α) (a b : Code α)
  | loop (c : α) (body : Code α)

inductive Fault where
  | arithmetic
  | exhausted

inductive Flow where
  | next (env : Env)
  | returned (value : Int)

abbrev Step := Env → Except Fault Flow
def checkedValue (x : Option Int) : Except Fault Int :=
  match x with
  | some v => .ok v
  | none => .error .arithmetic

def follow (a b : Step) : Step := fun ρ => do
  match ← a ρ with
  | .next σ => b σ
  | .returned x => return .returned x

def iterate (c : Env → Option Int) (body : Step) : Nat → Step
  | 0 => fun ρ => do
    let x ← checkedValue (c ρ)
    if x = 0 then return .next ρ
    throw Fault.exhausted
  | n+1 => fun ρ => do
    let x ← checkedValue (c ρ)
    if x = 0 then return .next ρ
    follow body (iterate c body n) ρ

def perform {α} (v : Env → α → Option Int) (fuel : Nat) : Code α → Step
  | .skip => fun ρ => .ok (.next ρ)
  | .store k e => fun ρ => do
    let x ← checkedValue (v ρ e)
    return .next (fun i => if i = k then x else ρ i)
  | .ret e => fun ρ => do
    let x ← checkedValue (v ρ e)
    return .returned x
  | .seq a b => follow (perform v fuel a) (perform v fuel b)
  | .cond c a b => fun ρ => do
    let x ← checkedValue (v ρ c)
    if x = 0 then perform v fuel b ρ else perform v fuel a ρ
  | .loop c body => iterate (fun ρ => v ρ c) (perform v fuel body) fuel

def compile : Code Src → Code Target
  | .skip => .skip
  | .store k e => .store k (lower e)
  | .ret e => .ret (lower e)
  | .seq a b => .seq (compile a) (compile b)
  | .cond c a b => .cond (lower c) (compile a) (compile b)
  | .loop c body => .loop (lower c) (compile body)

theorem code_lowering (fuel : Nat) (p : Code Src) :
    perform run fuel (compile p) = perform eval fuel p := by
  induction p <;> simp_all [compile, perform, lowering]

def observe (step : Step) (ρ : Env) : Except Fault (Option Int) := do
  match ← step ρ with
  | .returned x => return some x
  | .next _ => return none

theorem preserve_observation (fuel : Nat) (p : Code Src) (ρ : Env) :
    observe (perform run fuel (compile p)) ρ = observe (perform eval fuel p) ρ := by
  rw [code_lowering]
end Cdelta.Generator
