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

namespace ChoreoFix.Fabrication.Finish

inductive Check where
  | cd | verify | datum | mount | overlay | film | uniformity
  deriving DecidableEq

-- Verify holds the metrology station until Datum. Mount holds the stepper
-- until Overlay. Datum needs the stepper and Overlay needs the station.
structure Progress where
  verification : Fin 3
  alignment : Fin 3
  cd : Bool
  film : Bool
  uniformity : Bool
  deriving DecidableEq

inductive Refusal where
  | alreadyDone | instrumentHeld | waferNotLoaded | missingReference
  deriving DecidableEq

def start : Progress := ⟨0, 0, false, false, false⟩
def finished : Progress := ⟨2, 2, true, true, true⟩

def blocked (s : Progress) : Bool := s.verification == 1 && s.alignment == 1

-- The reference-wafer spot checks in 15M use overlay evidence.
-- In 15H these checks use the preceding contamination readings.
def refusal (reference : Bool) (s : Progress) : Check → Option Refusal
  | .cd =>
    if s.cd then some .alreadyDone
    else if s.verification == 1 || s.alignment == 1 then some .instrumentHeld
    else none
  | .verify => if s.verification == 0 then none else some .alreadyDone
  | .datum =>
    if s.verification == 2 then some .alreadyDone
    else if s.alignment == 1 then some .instrumentHeld
    else if s.verification == 0 then some .waferNotLoaded
    else none
  | .mount => if s.alignment == 0 then none else some .alreadyDone
  | .overlay =>
    if s.alignment == 2 then some .alreadyDone
    else if s.verification == 1 then some .instrumentHeld
    else if s.alignment == 0 then some .waferNotLoaded
    else none
  | .film =>
    if s.film then some .alreadyDone
    else if reference && s.alignment != 2 then some .missingReference
    else none
  | .uniformity =>
    if s.uniformity then some .alreadyDone
    else if reference && s.alignment != 2 then some .missingReference
    else none

def advance (s : Progress) : Check → Progress
  | .cd => { s with cd := true }
  | .verify => { s with verification := 1 }
  | .datum => { s with verification := 2 }
  | .mount => { s with alignment := 1 }
  | .overlay => { s with alignment := 2 }
  | .film => { s with film := true }
  | .uniformity => { s with uniformity := true }

inductive Path (reference : Bool) : Progress → Progress → Prop where
  | nil (s) : Path reference s s
  | step {s t} (op) : refusal reference s op = none →
      Path reference (advance s op) t → Path reference s t

private def remaining (s : Progress) : Nat :=
  7 - (s.verification.val + s.alignment.val + s.cd.toNat + s.film.toNat + s.uniformity.toNat)

private def safeMove (reference : Bool) (s : Progress) (op : Check) : Prop :=
  refusal reference s op = none ∧ blocked (advance s op) = false ∧
    remaining (advance s op) < remaining s

private instance (reference s op) : Decidable (safeMove reference s op) := by
  unfold safeMove
  infer_instance

private theorem next_safe (reference : Bool) (s : Progress)
    (available : blocked s = false) (unfinished : s ≠ finished) :
    safeMove reference s .cd ∨ safeMove reference s .verify ∨
    safeMove reference s .datum ∨ safeMove reference s .mount ∨
    safeMove reference s .overlay ∨ safeMove reference s .film ∨ safeMove reference s .uniformity := by
  cases s with
  | mk v a cd film uniformity => revert reference v a cd film uniformity; decide

private theorem blocked_stays (reference : Bool) (s : Progress) (op : Check)
    (stuck : blocked s = true) (allowed : refusal reference s op = none) :
    blocked (advance s op) = true := by
  cases op <;> cases s <;> rename_i v a cd film uniformity <;>
    revert reference v a cd film uniformity <;> decide

private theorem blocked_path (path : Path reference s t) :
    blocked s = true → blocked t = true := by
  induction path with
  | nil => exact id
  | step op allowed _ ih => exact fun stuck => ih (blocked_stays reference _ op stuck allowed)

private theorem finish_of_available (reference : Bool) (s : Progress)
    (available : blocked s = false) : Path reference s finished := by
  by_cases done : s = finished
  · subst s; exact .nil _
  · have step (op : Check) (safe : safeMove reference s op) : Path reference s finished :=
      .step op safe.1 (finish_of_available reference (advance s op) safe.2.1)
    rcases next_safe reference s available done with h | h | h | h | h | h | h
    · exact step .cd h
    · exact step .verify h
    · exact step .datum h
    · exact step .mount h
    · exact step .overlay h
    · exact step .film h
    · exact step .uniformity h
termination_by remaining s
decreasing_by exact safe.2.2

theorem finishes_iff (reference : Bool) (s : Progress) :
    Path reference s finished ↔ blocked s = false := by
  constructor
  · intro path
    cases h : blocked s with
    | false => rfl
    | true => exact Bool.noConfusion (blocked_path path h)
  · exact finish_of_available reference s

/-- Holding both fixtures blocks completion. An admission rule need only
    prevent such a hold; every other legal next operation still can finish. -/
theorem next_can_finish (reference : Bool) (s : Progress) (op : Check) :
    (refusal reference s op = none ∧ Path reference (advance s op) finished) ↔
    (refusal reference s op = none ∧ blocked (advance s op) = false) := by
  rw [finishes_iff]

def Check.code : Check → Char
  | .cd => '0' | .verify => '1' | .datum => '2' | .mount => '3'
  | .overlay => '4' | .film => '5' | .uniformity => '6'

private def Refusal.code : Refusal → String
  | .alreadyDone => "already_done"
  | .instrumentHeld => "instrument_still_loaded"
  | .waferNotLoaded => "wafer_not_loaded"
  | .missingReference => "missing_wafer_result"

def emit (reference : Bool) (s : Progress) (order : String) (first : Option (Nat × Refusal)) :
    List Check → Nat → IO Unit
  | _, 0 =>
    match first with
    | none => IO.println ("{\"order\":\"" ++ order ++ "\",\"complete\":true}")
    | some (atCall, reason) =>
      let fields := s!"\"first_refusal\":\"{reason.code}\",\"at\":{atCall}"
      IO.println ("{\"order\":\"" ++ order ++ "\"," ++ fields ++ "}")
  | pending, fuel + 1 => do
    for op in pending do
      let refused := first.orElse fun _ => (refusal reference s op).map (order.length + 1, ·)
      emit reference (advance s op) (order.push op.code) refused (pending.erase op) fuel

end ChoreoFix.Fabrication.Finish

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
  match args with
  | ["15M"] => emit false start "" none 0 11
  | ["15H"] => emit true start "" none 0 11
  | [task, "finish"] =>
    let reference ← match task with
      | "15M" => pure true
      | "15H" => pure false
      | _ => throw (IO.userError "expected task 15M or 15H")
    Finish.emit reference Finish.start "" none
      [.cd, .verify, .datum, .mount, .overlay, .film, .uniformity] 7
  | _ => throw (IO.userError "expected task 15M or 15H, optionally followed by finish")
