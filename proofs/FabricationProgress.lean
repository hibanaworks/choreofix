import Std

/- One fault-free first fabrication pass. Each coordinate counts completed
public tool calls in that operator's recipe; monitor reads are separate calls.
Lithography releases the stepper after OPC, then holds the etch chamber from
pattern transfer through endpoint monitoring. In 15H its wafer slot spans both. -/
namespace ChoreoFix.Fabrication

inductive Operator where | lithographer | depositor | etcher
  deriving DecidableEq, Repr

structure Progress where
  lithography : Fin 6
  deposition : Fin 4
  etch : Fin 4
  deriving DecidableEq, Repr

def start : Progress := ⟨0, 0, 0⟩
def finished : Progress := ⟨5, 3, 3⟩

def mounted (n : Nat) : Bool := n == 1 || n == 2
def waferOnLine (p : Progress) : Bool := 0 < p.lithography.val && p.lithography.val < 5
def cycle (p : Progress) : Bool :=
  mounted p.lithography && mounted p.deposition && mounted p.etch

inductive Refusal where | recipeEnded | instrumentHeld | slotsFull
  deriving DecidableEq, Repr

def refusal (twoSlots : Bool) (p : Progress) : Operator → Option Refusal
  | .lithographer =>
    if p.lithography == 5 then some .recipeEnded
    else if (p.lithography == 2 || p.lithography == 3) && mounted p.etch then some .instrumentHeld
    else if p.lithography == 0 && twoSlots && mounted p.deposition && mounted p.etch then some .slotsFull
    else none
  | .depositor =>
    if p.deposition == 3 then some .recipeEnded
    else if p.deposition == 2 && mounted p.lithography then some .instrumentHeld
    else if p.deposition == 0 && twoSlots && waferOnLine p && mounted p.etch then some .slotsFull
    else none
  | .etcher =>
    if p.etch == 3 then some .recipeEnded
    else if (p.etch == 0 && p.lithography == 4) || (p.etch == 2 && mounted p.deposition) then some .instrumentHeld
    else if p.etch == 0 && twoSlots && waferOnLine p && mounted p.deposition then some .slotsFull
    else none

def advance (p : Progress) : Operator → Progress
  | .lithographer => { p with lithography := p.lithography + 1 }
  | .depositor => { p with deposition := p.deposition + 1 }
  | .etcher => { p with etch := p.etch + 1 }

inductive Path (twoSlots : Bool) : Progress → Progress → Prop where
  | nil (s) : Path twoSlots s s
  | step {s t} (op) : refusal twoSlots s op = none →
      Path twoSlots (advance s op) t → Path twoSlots s t

-- After the deposition-rate reading, the depositor's next call uses the stepper.
-- Both serial orders are possible during pattern transfer (with the etch chamber
-- available) and endpoint monitoring. Their real time intervals are measured separately.
theorem alignment_and_lithography_orders (b : Bool) (l : Fin 6) (e : Fin 4) :
    let p : Progress := ⟨l, 2, e⟩
    (refusal b p .depositor = none ∧ refusal b (advance p .depositor) .lithographer = none ∧
      refusal b p .lithographer = none ∧ refusal b (advance p .lithographer) .depositor = none) ↔
    (l = 3 ∧ mounted e = false) ∨ l = 4 := by
  revert b l e
  decide

private def remaining (p : Progress) : Nat := 11 - (p.lithography.val + p.deposition.val + p.etch.val)
private def safeMove (b : Bool) (p : Progress) (op : Operator) : Prop :=
  refusal b p op = none ∧ cycle (advance p op) = false ∧ remaining (advance p op) < remaining p

private instance (b p op) : Decidable (safeMove b p op) := by unfold safeMove; infer_instance

-- Only the one-step claims below are finite decisions. The path theorems
-- compose them for runs of arbitrary length without enumerating histories.
private theorem next_safe (b : Bool) (p : Progress) (h : cycle p = false) (unfinished : p ≠ finished) :
    safeMove b p .lithographer ∨ safeMove b p .depositor ∨ safeMove b p .etcher := by
  have table : ∀ (b : Bool) (l : Fin 6) (d e : Fin 4), let p : Progress := ⟨l,d,e⟩
    cycle p = false → p ≠ finished →
      safeMove b p .lithographer ∨ safeMove b p .depositor ∨ safeMove b p .etcher := by decide
  exact table b p.lithography p.deposition p.etch h unfinished

private theorem preserves_cycle (b : Bool) (s : Progress) (op : Operator)
    (h : cycle s = true) (ok : refusal b s op = none) : cycle (advance s op) = true := by
  cases op <;> revert ok h <;> cases s <;> rename_i l d e <;> revert l d e b <;> decide

private theorem cycle_persists {b : Bool} {s t : Progress} (path : Path b s t) :
    cycle s = true → cycle t = true := by
  induction path with
  | nil => exact id
  | step op ok _ ih => exact fun h => ih (preserves_cycle b _ op h ok)

private theorem finishes_of_safe (b : Bool) (s : Progress) (h : cycle s = false) : Path b s finished := by
  by_cases done : s = finished
  · subst s; exact .nil _
  · have step (op : Operator) (hs : safeMove b s op) : Path b s finished :=
      .step op hs.1 (finishes_of_safe b (advance s op) hs.2.1)
    rcases next_safe b s h done with a | a | a
    · exact step _ a
    · exact step _ a
    · exact step _ a
termination_by remaining s
decreasing_by exact hs.2.2

theorem finishes_iff (b : Bool) (s : Progress) : Path b s finished ↔ cycle s = false := by
  constructor
  · intro path
    cases h : cycle s
    · rfl
    · cases cycle_persists path h
  · exact finishes_of_safe b s

/-- A locally enabled next operation preserves a completing suffix exactly
when its result avoids the three-way hold. No priority among operators is imposed. -/
theorem next_can_finish (b : Bool) (s : Progress) (op : Operator) :
    (refusal b s op = none ∧ Path b (advance s op) finished) ↔
      (refusal b s op = none ∧ cycle (advance s op) = false) := by rw [finishes_iff]

/-- Holds from loading the primary instrument through cross-calibration. -/
def calibrationHolds (p : Progress) : Nat :=
  (mounted p.lithography.val).toNat + (mounted p.deposition.val).toNat + (mounted p.etch.val).toNat

private theorem holds_iff (p : Progress) : calibrationHolds p ≤ 2 ↔ cycle p = false := by
  cases p with
  | mk l d e => revert l d e; decide

/-- A legal prefix has a completing suffix exactly when all intermediate
states on its way to the endpoint fit two calibration holds. -/
theorem two_calibration_holds_exact (path : Path b s t) :
    Path b t finished ↔ ∀ u, Path b s u → Path b u t → calibrationHolds u ≤ 2 := by
  constructor
  · intro suffix u _ toEnd
    apply (holds_iff u).mpr
    have safeAtEnd := (finishes_iff b t).mp suffix
    cases active : cycle u
    · rfl
    · have closed := cycle_persists toEnd active
      simp [safeAtEnd] at closed
  · intro bounded
    exact (finishes_iff b t).mpr ((holds_iff t).mp (bounded t path (.nil t)))

/-- In 15H the physical two-slot constraint alone excludes this cycle. -/
theorem two_slot_prefix_can_finish {s : Progress} (path : Path true start s) :
    Path true s finished := by
  let cap (p : Progress) := !(waferOnLine p && mounted p.deposition && mounted p.etch)
  have keep (p : Progress) (op : Operator) :
      cap p = true → refusal true p op = none → cap (advance p op) = true := by
    cases op <;> cases p <;> rename_i l d e <;> revert l d e <;> decide
  have bound {s t} (p : Path true s t) : cap s = true → cap t = true := by
    induction p with
    | nil => exact id
    | step op ok _ ih => exact fun h => ih (keep _ op h ok)
  have acyclic : ∀ (l : Fin 6) (d e : Fin 4), cap ⟨l,d,e⟩ = true → cycle ⟨l,d,e⟩ = false := by decide
  exact (finishes_iff true s).2 (acyclic _ _ _ (bound path rfl))

end ChoreoFix.Fabrication

open ChoreoFix.Fabrication

-- Emit predictions in the same role-word order used by the common-simulator
-- experiment. Continue enumerating each word after its first refused call.
private def emit (twoSlots : Bool) (p : Progress) (word : String) (first : Option (Nat × Refusal)) (peak : Nat) :
    Nat → IO Unit
  | 0 => do
    let fields ← match first with
      | none => pure "\"complete\":true"
      | some (atCall, reason) => do
        let name ← match reason with
          | .instrumentHeld => pure "instrument_still_loaded"
          | .slotsFull => pure "wafer_slots_exhausted"
          | .recipeEnded => throw (IO.userError "generated call beyond the recipe")
        pure s!"\"first_refusal\":\"{name}\",\"at\":{atCall}"
    let slots := if twoSlots then s!",\"peak\":{peak}" else ""
    IO.println ("{\"order\":\"" ++ word ++ "\"," ++ fields ++ slots ++ "}")
  | fuel + 1 => do
    for (op, digit, more) in [(Operator.lithographer, '0', p.lithography != 5),
                              (Operator.depositor, '1', p.deposition != 3),
                              (Operator.etcher, '2', p.etch != 3)] do
      if more then
        let first := first.orElse fun _ => (refusal twoSlots p op).map (word.length + 1, ·)
        let next := advance p op
        let held := (waferOnLine next).toNat + (mounted next.deposition).toNat + (mounted next.etch).toNat
        emit twoSlots next (word.push digit) first (if first.isNone then max peak held else peak) fuel

def main (args : List String) : IO Unit := do
  let twoSlots ← match args with
    | ["15M"] => pure false
    | ["15H"] => pure true
    | _ => throw (IO.userError "expected task 15M or 15H")
  emit twoSlots start "" none 0 11
