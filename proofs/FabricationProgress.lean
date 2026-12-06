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

inductive Path (admit : Progress → Operator → Option Refusal) :
    Progress → List Operator → Progress → Prop where
  | nil (s) : Path admit s [] s
  | step {s t operations} (op) : admit s op = none →
      Path admit (advance s op) operations t → Path admit s (op :: operations) t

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

/-- After pattern inspection frees the lithography slot, the etcher can load
    and read the rate while the deposited wafer still occupies the CVD chamber.
    The chamber becomes available for the stress reading after alignment. -/
theorem etch_before_alignment (p : Progress)
    (patternInspected : p.lithography.val = 5)
    (depositionRateRead : p.deposition.val = 2)
    (etchUnloaded : p.etch.val = 0) :
    let etched := advance p .etcher
    let rateRead := advance etched .etcher
    refusal true p .etcher = none ∧
      refusal true etched .etcher = none ∧
      refusal true rateRead .etcher = some .instrumentHeld ∧
      refusal true rateRead .depositor = none ∧
      refusal true (advance rateRead .depositor) .etcher = none := by
  obtain ⟨lithography, deposition, etch⟩ := p
  have lithographyDone : lithography = 5 := Fin.ext patternInspected
  have depositionHeld : deposition = 2 := Fin.ext depositionRateRead
  have etchReady : etch = 0 := Fin.ext etchUnloaded
  subst lithography
  subst deposition
  subst etch
  exact ⟨rfl, rfl, rfl, rfl, rfl⟩

/-- With exposure and etch mounted, etch stress can use the idle CVD chamber.
    That reading releases the wafer slot and the etch chamber, allowing the
    third mount and the profile read in either order. -/
theorem growth_and_profile_after_etch_stress (p : Progress)
    (doseRead : p.lithography.val = 2)
    (depositionUnloaded : p.deposition.val = 0)
    (etchRateRead : p.etch.val = 2) :
    let released := advance p .etcher
    refusal true p .depositor = some .slotsFull ∧
      refusal true p .lithographer = some .instrumentHeld ∧
      refusal true p .etcher = none ∧
      refusal true released .depositor = none ∧
      refusal true released .lithographer = none ∧
      refusal true (advance released .depositor) .lithographer = none ∧
      refusal true (advance released .lithographer) .depositor = none := by
  obtain ⟨lithography, deposition, etch⟩ := p
  have lithographyReady : lithography = 2 := Fin.ext doseRead
  have depositionReady : deposition = 0 := Fin.ext depositionUnloaded
  have etchReady : etch = 2 := Fin.ext etchRateRead
  subst lithography
  subst deposition
  subst etch
  exact ⟨rfl, rfl, rfl, rfl, rfl, rfl, rfl⟩

/-- Alignment frees a slot and the stepper while the etcher still holds RIE.
    Exposure and stress are both available and neither disables the other. -/
theorem exposure_and_stress_after_alignment (p : Progress)
    (lithographyUnloaded : p.lithography.val = 0)
    (depositionRateRead : p.deposition.val = 2)
    (etchRateRead : p.etch.val = 2) :
    let aligned := advance p .depositor
    refusal true p .lithographer = some .slotsFull ∧
      refusal true p .etcher = some .instrumentHeld ∧
      refusal true p .depositor = none ∧
      refusal true aligned .lithographer = none ∧
      refusal true aligned .etcher = none ∧
      refusal true (advance aligned .lithographer) .etcher = none ∧
      refusal true (advance aligned .etcher) .lithographer = none := by
  obtain ⟨lithography, deposition, etch⟩ := p
  have lithographyReady : lithography = 0 := Fin.ext lithographyUnloaded
  have depositionReady : deposition = 2 := Fin.ext depositionRateRead
  have etchReady : etch = 2 := Fin.ext etchRateRead
  subst lithography
  subst deposition
  subst etch
  exact ⟨rfl, rfl, rfl, rfl, rfl, rfl, rfl⟩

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

private theorem cycle_persists {b : Bool} {s t : Progress}
    (path : Path (refusal b) s operations t) :
    cycle s = true → cycle t = true := by
  induction path with
  | nil => exact id
  | step op ok _ ih => exact fun h => ih (preserves_cycle b _ op h ok)

private theorem finishes_of_safe (b : Bool) (s : Progress) (h : cycle s = false) :
    ∃ operations, Path (refusal b) s operations finished := by
  by_cases done : s = finished
  · subst s; exact ⟨[], .nil _⟩
  · have step (op : Operator) (hs : safeMove b s op) :
        ∃ operations, Path (refusal b) s operations finished := by
      obtain ⟨operations, rest⟩ := finishes_of_safe b (advance s op) hs.2.1
      exact ⟨op :: operations, .step op hs.1 rest⟩
    rcases next_safe b s h done with a | a | a
    · exact step _ a
    · exact step _ a
    · exact step _ a
termination_by remaining s
decreasing_by exact hs.2.2

theorem finishes_iff (b : Bool) (s : Progress) :
    (∃ operations, Path (refusal b) s operations finished) ↔ cycle s = false := by
  constructor
  · rintro ⟨_, path⟩
    cases h : cycle s
    · rfl
    · cases cycle_persists path h
  · exact finishes_of_safe b s

/-- A locally enabled next operation preserves a completing suffix exactly
when its result avoids the three-way hold. No priority among operators is imposed. -/
theorem next_can_finish (b : Bool) (s : Progress) (op : Operator) :
    (refusal b s op = none ∧ ∃ rest, Path (refusal b) (advance s op) rest finished) ↔
      (refusal b s op = none ∧ cycle (advance s op) = false) := by rw [finishes_iff]

/-- Holds from loading the primary instrument through cross-calibration. -/
def calibrationHolds (p : Progress) : Nat :=
  (mounted p.lithography.val).toNat + (mounted p.deposition.val).toNat + (mounted p.etch.val).toNat

def hasCalibrationHold (p : Progress) : Operator → Bool
  | .lithographer => mounted p.lithography.val
  | .depositor => mounted p.deposition.val
  | .etcher => mounted p.etch.val

def calibrationTarget : Operator → Operator
  | .lithographer => .etcher
  | .depositor => .lithographer
  | .etcher => .depositor

def calibrationReady (p : Progress) : Operator → Prop
  | .lithographer => p.lithography.val = 2
  | .depositor => p.deposition.val = 2
  | .etcher => p.etch.val = 2

theorem calibration_admission_at_sensor_read (p : Progress) (op : Operator)
    (ready : calibrationReady p op) :
    refusal false p op = none ↔ hasCalibrationHold p (calibrationTarget op) = false := by
  cases p with
  | mk lithography deposition etch =>
    cases op <;> unfold calibrationReady at ready <;>
      revert lithography deposition etch ready <;> decide

private theorem two_holds_pairs (p : Progress) (two : calibrationHolds p = 2) :
    (hasCalibrationHold p .lithographer = true ∧
      hasCalibrationHold p .depositor = true ∧ hasCalibrationHold p .etcher = false) ∨
    (hasCalibrationHold p .depositor = true ∧
      hasCalibrationHold p .etcher = true ∧ hasCalibrationHold p .lithographer = false) ∨
    (hasCalibrationHold p .etcher = true ∧
      hasCalibrationHold p .lithographer = true ∧ hasCalibrationHold p .depositor = false) := by
  cases p with
  | mk lithography deposition etch =>
    revert lithography deposition etch two
    decide

/-- Before either holder releases, exactly one of the two held wafers has an
    unloaded calibration target. This holds even before the monitor read. -/
theorem two_holds_choose_calibration_by_target (p : Progress) (two : calibrationHolds p = 2) :
    ∃ op, hasCalibrationHold p op = true ∧
      hasCalibrationHold p (calibrationTarget op) = false ∧
      ∀ other, hasCalibrationHold p other = true →
        hasCalibrationHold p (calibrationTarget other) = false → other = op := by
  rcases two_holds_pairs p two with ⟨litho, dep, etch⟩ | ⟨dep, etch, litho⟩ | ⟨etch, litho, dep⟩
  · refine ⟨.lithographer, litho, etch, ?_⟩
    intro other held target
    cases other <;> simp_all [calibrationTarget]
  · refine ⟨.depositor, dep, litho, ?_⟩
    intro other held target
    cases other <;> simp_all [calibrationTarget]
  · refine ⟨.etcher, etch, dep, ?_⟩
    intro other held target
    cases other <;> simp_all [calibrationTarget]

/-- With two wafers mounted, the tool a third operator would mount is the
    physical target of the only available cross-calibration. -/
theorem third_mount_requires_the_calibration_target (p : Progress) (two : calibrationHolds p = 2)
    (waiting : Operator) (waitingFree : hasCalibrationHold p waiting = false) :
    ∃ holder, hasCalibrationHold p holder = true ∧ calibrationTarget holder = waiting ∧
      ∀ other, hasCalibrationHold p other = true →
        hasCalibrationHold p (calibrationTarget other) = false → other = holder := by
  obtain ⟨holder, held, targetFree, unique⟩ := two_holds_choose_calibration_by_target p two
  refine ⟨holder, held, ?_, unique⟩
  rcases two_holds_pairs p two with ⟨litho, dep, etch⟩ | ⟨dep, etch, litho⟩ | ⟨etch, litho, dep⟩ <;>
    cases waiting <;> cases holder <;> simp_all [calibrationTarget]

/-- Model the physical hold created by a successful fresh load. The earlier
calibration of this operator may already have completed. -/
def loadForCalibration (p : Progress) : Operator → Progress
  | .lithographer => { p with lithography := 1 }
  | .depositor => { p with deposition := 1 }
  | .etcher => { p with etch := 1 }

/-- For any operator without a current hold, a fresh load preserves the
two-hold limit exactly when there is space before the load. The result has
no first-visit assumption and applies after a successful calibration too. -/
theorem fresh_calibration_load_fits (p : Progress) (op : Operator)
    (free : hasCalibrationHold p op = false) :
    calibrationHolds (loadForCalibration p op) ≤ 2 ↔ calibrationHolds p < 2 := by
  cases p with
  | mk lithography deposition etch =>
    cases op <;> revert lithography deposition etch <;> decide

/-- The two held wafers admit a unique calibration direction. The first
holder releases if the newcomer needs its instrument. Otherwise the
newcomer releases and the first hold stays available for another arrival.
A holder's monitor must complete before that holder can calibrate. -/
theorem calibration_direction_after_load (p : Progress)
    (first newcomer candidate : Operator)
    (single : calibrationHolds p = 1)
    (held : hasCalibrationHold p first = true)
    (distinct : first ≠ newcomer) :
    let pair := loadForCalibration p newcomer
    (hasCalibrationHold pair candidate = true ∧
      hasCalibrationHold pair (calibrationTarget candidate) = false) ↔
      candidate = if calibrationTarget newcomer = first then first else newcomer := by
  cases p with
  | mk lithography deposition etch =>
    cases first <;> cases newcomer <;> cases candidate <;>
      revert lithography deposition etch <;> decide

/-- Completing the sensor read releases this operator's physical hold.
A distinct holder keeps its original hold through the read. -/
theorem calibration_read_releases_only_its_hold (p : Progress) (op other : Operator)
    (ready : calibrationReady p op) :
    hasCalibrationHold (advance p op) other =
      (decide (other ≠ op) && hasCalibrationHold p other) := by
  cases p with
  | mk lithography deposition etch =>
    cases op <;> cases other <;> unfold calibrationReady at ready <;>
      revert lithography deposition etch <;> decide

/-- Every possible second holder is either the next holder in the
calibration cycle or one that completes while the first hold remains. -/
theorem calibration_choices_are_two_directions (first newcomer : Operator)
    (distinct : first ≠ newcomer) :
    (calibrationTarget newcomer = first) ≠ (calibrationTarget first = newcomer) := by
  cases first <;> cases newcomer <;> simp_all [calibrationTarget]

private theorem calibration_pair_members (p : Progress)
    (first newcomer candidate : Operator)
    (single : calibrationHolds p = 1)
    (held : hasCalibrationHold p first = true)
    (distinct : first ≠ newcomer) :
    hasCalibrationHold (loadForCalibration p newcomer) candidate = true ↔
      candidate = first ∨ candidate = newcomer := by
  cases p with
  | mk lithography deposition etch =>
    cases first <;> cases newcomer <;> cases candidate <;>
      revert lithography deposition etch <;> decide

/-- In the completed-call model, after a second load the holder that has
finished monitoring can calibrate exactly when its target is the free
instrument. The direction depends only on the two holders, including after
a remount. -/
theorem paired_calibration_admitted_iff (p q : Progress)
    (first newcomer op : Operator)
    (single : calibrationHolds p = 1)
    (held : hasCalibrationHold p first = true)
    (distinct : first ≠ newcomer)
    (sameHolds : ∀ other, hasCalibrationHold q other =
      hasCalibrationHold (loadForCalibration p newcomer) other)
    (ready : calibrationReady q op) :
    refusal false q op = none ↔
      op = if calibrationTarget newcomer = first then first else newcomer := by
  have atSensor : hasCalibrationHold q op = true := by
    cases op <;> unfold calibrationReady at ready <;>
      simp [hasCalibrationHold, mounted, ready]
  rw [sameHolds op] at atSensor
  rw [calibration_admission_at_sensor_read q op ready, sameHolds (calibrationTarget op)]
  exact Iff.trans ⟨fun free => ⟨atSensor, free⟩, And.right⟩
    (calibration_direction_after_load p first newcomer op single held distinct)

/-- After any monitor work that preserves the two physical holds, an
admitted calibration identifies both the release and its exact survivor.
This rule applies on reentry as well as on the first pair of mount requests. -/
theorem paired_calibration_retains_exactly_one (p q : Progress)
    (first newcomer op : Operator)
    (single : calibrationHolds p = 1)
    (held : hasCalibrationHold p first = true)
    (distinct : first ≠ newcomer)
    (sameHolds : ∀ other, hasCalibrationHold q other =
      hasCalibrationHold (loadForCalibration p newcomer) other)
    (ready : calibrationReady q op)
    (admitted : refusal false q op = none) :
    let firstReturns := calibrationTarget newcomer = first
    (op = if firstReturns then first else newcomer) ∧
    ∀ other, hasCalibrationHold (advance q op) other = true ↔
      other = if firstReturns then newcomer else first := by
  have releases :=
    (paired_calibration_admitted_iff p q first newcomer op single held distinct sameHolds ready).mp
      admitted
  dsimp
  refine ⟨releases, ?_⟩
  intro other
  rw [calibration_read_releases_only_its_hold _ _ _ ready, Bool.and_eq_true, decide_eq_true_eq,
    sameHolds, calibration_pair_members p first newcomer other single held distinct]
  by_cases newerNeedsFirst : calibrationTarget newcomer = first
  · simp [newerNeedsFirst] at releases ⊢
    subst op
    exact ⟨fun ⟨ne, pair⟩ => pair.resolve_left ne, fun eq => ⟨eq ▸ Ne.symm distinct, Or.inr eq⟩⟩
  · simp [newerNeedsFirst] at releases ⊢
    subst op
    exact ⟨fun ⟨ne, pair⟩ => pair.resolve_right ne, fun eq => ⟨eq ▸ distinct, Or.inl eq⟩⟩

private def readyHold (p : Progress) : Operator → Progress
  | .lithographer => if p.lithography.val = 1 then advance p .lithographer else p
  | .depositor => if p.deposition.val = 1 then advance p .depositor else p
  | .etcher => if p.etch.val = 1 then advance p .etcher else p

private theorem readyHoldProperties (p : Progress) (holder other : Operator)
    (held : hasCalibrationHold p holder = true) :
    let q := readyHold p holder
    (q = p ∨ refusal false p holder = none ∧ q = advance p holder) ∧
      calibrationReady q holder ∧
      hasCalibrationHold q other = hasCalibrationHold p other := by
  cases p with
  | mk lithography deposition etch =>
    dsimp only
    cases holder <;> cases other <;> unfold calibrationReady <;>
      revert lithography deposition etch <;> decide

private theorem oneHoldAfterCalibration (p : Progress) (holder : Operator)
    (full : calibrationHolds p = 2) (ready : calibrationReady p holder) :
    calibrationHolds (advance p holder) = 1 := by
  cases p with
  | mk lithography deposition etch =>
    cases holder <;> unfold calibrationReady at ready <;>
      revert lithography deposition etch <;> decide

/-- With both slots held, a waiting fresh load or reload can obtain capacity
after the compatible holder calibrates. That holder needs at most one monitor
read, and the other holder need not surrender its instrument. This concerns
the mount-to-calibration portion of the physical model. -/
theorem waiting_calibration_can_obtain_capacity (p : Progress) (waiting : Operator)
    (full : calibrationHolds p = 2) (unloaded : hasCalibrationHold p waiting = false) :
    ∃ holder q,
      hasCalibrationHold p holder = true ∧
      (q = p ∨ refusal false p holder = none ∧ q = advance p holder) ∧
      calibrationReady q holder ∧ refusal false q holder = none ∧
      calibrationHolds (advance q holder) = 1 ∧
      (∀ other, other ≠ holder →
        hasCalibrationHold (advance q holder) other = hasCalibrationHold p other) ∧
      calibrationHolds (loadForCalibration (advance q holder) waiting) ≤ 2 := by
  obtain ⟨holder, held, targetFree, _⟩ := two_holds_choose_calibration_by_target p full
  let q := readyHold p holder
  obtain ⟨monitor, ready, _⟩ := readyHoldProperties p holder holder held
  have holdPreserved (other : Operator) :
      hasCalibrationHold q other = hasCalibrationHold p other :=
    (readyHoldProperties p holder other held).2.2
  have sameCount : calibrationHolds q = calibrationHolds p := by
    change (hasCalibrationHold q .lithographer).toNat +
      (hasCalibrationHold q .depositor).toNat + (hasCalibrationHold q .etcher).toNat = _
    rw [holdPreserved, holdPreserved, holdPreserved]
    rfl
  have calibrated : refusal false q holder = none :=
    (calibration_admission_at_sensor_read q holder ready).2
      ((holdPreserved (calibrationTarget holder)).trans targetFree)
  have one := oneHoldAfterCalibration q holder (sameCount.trans full) ready
  have unchanged (other : Operator) (distinct : other ≠ holder) :
      hasCalibrationHold (advance q holder) other = hasCalibrationHold p other := by
    rw [calibration_read_releases_only_its_hold q holder other ready]
    simp [distinct, holdPreserved other]
  have waitingUnchanged : hasCalibrationHold (advance q holder) waiting = false := by
    rw [calibration_read_releases_only_its_hold q holder waiting ready]
    simp [holdPreserved waiting, unloaded]
  have space : calibrationHolds (advance q holder) < 2 := by omega
  exact ⟨holder, q, held, monitor, ready, calibrated, one, unchanged,
    (fresh_calibration_load_fits _ _ waitingUnchanged).2 space⟩

private theorem holds_iff (p : Progress) : calibrationHolds p ≤ 2 ↔ cycle p = false := by
  cases p with
  | mk l d e => revert l d e; decide

def calibrationAdmission (b : Bool) (p : Progress) (op : Operator) : Option Refusal :=
  refusal b p op <|> if calibrationHolds (advance p op) ≤ 2 then none else some .slotsFull

private theorem calibration_step_iff (b : Bool) (p : Progress) (op : Operator) :
    calibrationAdmission b p op = none ↔
      refusal b p op = none ∧ calibrationHolds (advance p op) ≤ 2 := by
  unfold calibrationAdmission
  cases refusal b p op <;> by_cases fit : calibrationHolds (advance p op) ≤ 2 <;> simp [fit]

private theorem forget_calibration_limit
    (path : Path (calibrationAdmission b) s operations t) : Path (refusal b) s operations t := by
  induction path with
  | nil s => exact .nil s
  | step op allowed _ rest => exact .step op ((calibration_step_iff _ _ _).mp allowed).1 rest

private theorem admitted_stays_safe (path : Path (calibrationAdmission b) s operations t) :
    cycle s = false → cycle t = false := by
  induction path with
  | nil => exact id
  | step op allowed _ rest =>
    exact fun _ => rest ((holds_iff _).mp ((calibration_step_iff _ _ _).mp allowed).2)

private theorem enforce_calibration_limit (path : Path (refusal b) s operations t)
    (safe : cycle t = false) : Path (calibrationAdmission b) s operations t := by
  induction path with
  | nil s => exact .nil s
  | step op allowed tail rest =>
    refine .step op ((calibration_step_iff _ _ _).mpr ⟨allowed, (holds_iff _).mpr ?_⟩) (rest safe)
    cases reached : cycle (advance _ op) with
    | false => rfl
    | true => exact Bool.noConfusion (safe.symm.trans (cycle_persists tail reached))

/-- The two-hold admission rule preserves the exact order of every first-pass
prefix with a completing suffix. It also guarantees a completing suffix for
every admitted prefix starting from an available state. -/
theorem two_calibration_holds_exact (initial : cycle s = false) :
    Path (calibrationAdmission b) s operations t ↔
      Path (refusal b) s operations t ∧ ∃ rest, Path (refusal b) t rest finished := by
  constructor
  · intro path
    exact ⟨forget_calibration_limit path, (finishes_iff b t).mpr (admitted_stays_safe path initial)⟩
  · rintro ⟨path, suffix⟩
    exact enforce_calibration_limit path ((finishes_iff b t).mp suffix)

theorem calibration_prefix_completes (path : Path (calibrationAdmission b) start operations t) :
    ∃ rest, Path (calibrationAdmission b) t rest finished := by
  obtain ⟨rest, completion⟩ := ((two_calibration_holds_exact rfl).mp path).2
  exact ⟨rest, enforce_calibration_limit completion rfl⟩

/-- The first-pass history can include a failed attempt for which the
    instrument retained the previous wafer. Both outcomes require admission.
    The completed-call projection erases only failures with this contract. -/
inductive CalibrationAttempts (b : Bool) :
    Progress → List (Operator × Bool) → Progress → Prop where
  | nil (p : Progress) : CalibrationAttempts b p [] p
  | completed (op : Operator) : calibrationAdmission b p op = none →
      CalibrationAttempts b (advance p op) attempts t →
      CalibrationAttempts b p ((op, true) :: attempts) t
  | retained (op : Operator) : calibrationAdmission b p op = none →
      CalibrationAttempts b p attempts t →
      CalibrationAttempts b p ((op, false) :: attempts) t

theorem calibration_attempts_completed_path (path : CalibrationAttempts b s attempts t) :
    Path (calibrationAdmission b) s
      (attempts.filterMap (fun (op, completed) => if completed then some op else none)) t := by
  induction path with
  | nil => exact .nil _
  | completed op admitted _ ih => exact .step op admitted ih
  | retained _ _ _ ih => exact ih

/-- A failed read of an already mounted wafer returns to the very same
    admissible attempt. Its repetition consumes neither hold nor capacity. -/
theorem calibration_retry_preserves_capacity_and_completion
    (path : CalibrationAttempts b start attempts t) :
    calibrationHolds t ≤ 2 ∧ ∃ rest, Path (calibrationAdmission b) t rest finished := by
  have completed := calibration_attempts_completed_path path
  exact ⟨(holds_iff t).mpr (admitted_stays_safe completed rfl),
    calibration_prefix_completes completed⟩

theorem any_two_loads_start (first second : Operator) (distinct : first ≠ second) :
    calibrationAdmission false start first = none ∧
      calibrationAdmission false (advance start first) second = none := by
  cases first <;> cases second <;> first | contradiction | decide

/-- In 15H the physical two-slot constraint alone excludes this cycle. -/
theorem two_slot_prefix_can_finish {s : Progress} (path : Path (refusal true) start operations s) :
    ∃ rest, Path (refusal true) s rest finished := by
  let cap (p : Progress) := !(waferOnLine p && mounted p.deposition && mounted p.etch)
  have keep (p : Progress) (op : Operator) :
      cap p = true → refusal true p op = none → cap (advance p op) = true := by
    cases op <;> cases p <;> rename_i l d e <;> revert l d e <;> decide
  have bound {s t actions} (p : Path (refusal true) s actions t) : cap s = true → cap t = true := by
    induction p with
    | nil => exact id
    | step op ok _ ih => exact fun h => ih (keep _ op h ok)
  have acyclic : ∀ (l : Fin 6) (d e : Fin 4), cap ⟨l,d,e⟩ = true → cycle ⟨l,d,e⟩ = false := by decide
  exact (finishes_iff true s).2 (acyclic _ _ _ (bound path rfl))

/-- Physical occupancy and the start of the next use are ordered by the
boundary at which ownership is returned, even when a reply is still unread.
Growth can finish before or after alignment. Each calibration may take an
arbitrary number of attempts before its successful end. -/
theorem calibration_releases_before_third_mount
    {exposureStart growthStart growthEnd etchStart : Nat}
    {opcStart opcEnd alignmentStart alignmentEnd stressStart stressEnd : Nat}
    (opc : opcStart ≤ opcEnd) (alignment : alignmentStart ≤ alignmentEnd)
    (stress : stressStart ≤ stressEnd)
    (stepper : alignmentEnd < exposureStart ∨ opcEnd < alignmentStart)
    (etch : opcEnd < etchStart ∨ stressEnd < opcStart)
    (cvd : stressEnd < growthStart ∨ (alignmentEnd < stressStart ∧ growthEnd < stressStart)) :
    opcEnd < max exposureStart (max growthStart etchStart) ∨
      alignmentEnd < max exposureStart (max growthStart etchStart) ∨
      stressEnd < max exposureStart (max growthStart etchStart) := by
  rcases stepper with beforeExposure | afterOPC
  · exact Or.inr (Or.inl (Nat.lt_of_lt_of_le beforeExposure (Nat.le_max_left _ _)))
  rcases etch with beforeEtch | afterStress
  · exact Or.inl (Nat.lt_of_lt_of_le beforeEtch
      (Nat.le_trans (Nat.le_max_right _ _) (Nat.le_max_right _ _)))
  rcases cvd with beforeGrowth | afterGrowth
  · exact Or.inr (Or.inr (Nat.lt_of_lt_of_le beforeGrowth
      (Nat.le_trans (Nat.le_max_left _ _) (Nat.le_max_right _ _))))
  omega

/-- Given the actual release of the CVD chamber for stress, fixture
    exclusivity during 15M rework is equivalent to five cases. The cases
    can be distinguished by the starts of real calls: alignment or exposure,
    reactive etch or OPC, and reactive etch or pattern transfer. Growth
    completion and inspection reports do not select a case. Boundaries are
    logical ordinals; fixture holds can span arbitrary failed attempts. -/
theorem rework_fixture_order_iff
    {growthEnd exposureStart alignmentStart alignmentEnd : Nat}
    {opcStart opcEnd patternStart patternReturned reactiveStart stressStart stressEnd : Nat}
    (alignment : alignmentStart ≤ alignmentEnd)
    (exposure : exposureStart ≤ opcStart)
    (opc : opcStart ≤ opcEnd)
    (pattern : opcEnd ≤ patternStart)
    (inspection : patternStart ≤ patternReturned)
    (reactive : reactiveStart ≤ stressStart)
    (stress : stressStart ≤ stressEnd)
    (cvd : max growthEnd alignmentEnd < stressStart) :
    ((alignmentEnd < exposureStart ∨ opcEnd < alignmentStart) ∧
      (stressEnd < opcStart ∨ opcEnd < reactiveStart) ∧
      (stressEnd < patternStart ∨ patternReturned < reactiveStart)) ↔
    (if alignmentStart < exposureStart then
      alignmentEnd < exposureStart ∧
        (if reactiveStart < opcStart then stressEnd < opcStart
         else opcEnd < reactiveStart ∧
           (if reactiveStart < patternStart then stressEnd < patternStart
            else patternReturned < reactiveStart))
     else
       opcEnd < alignmentStart ∧ opcEnd < reactiveStart ∧
         (if reactiveStart < patternStart then stressEnd < patternStart
          else patternReturned < reactiveStart)) := by
  have releasesBeforeStress := Nat.lt_of_le_of_lt (Nat.le_max_right growthEnd alignmentEnd) cvd
  split
  · split
    · omega
    · split <;> omega
  · split <;> omega

/-- The current deposition load occupies the fixture until the growth effect
    and its successful alignment have both completed. The first-pass model
    above projects only completed calls; this adds the pending growth boundary. -/
def depositionChamberHeld (p : Progress) (growthComplete : Bool) : Bool :=
  p.deposition.val != 0 && (mounted p.deposition.val || !growthComplete)

theorem deposition_release_requires_both (p : Progress) (growthComplete : Bool)
    (loaded : p.deposition.val ≠ 0) :
    depositionChamberHeld p growthComplete = false ↔
      growthComplete = true ∧ p.deposition.val = 3 := by
  simp [depositionChamberHeld, mounted, loaded]
  constructor
  · rintro ⟨⟨neOne, neTwo⟩, complete⟩
    exact ⟨complete, by have := p.deposition.isLt; omega⟩
  · rintro ⟨complete, aligned⟩
    simp [complete, aligned]

/-- Alignment may complete first. It releases the fixture only if the same
    load's growth has also finished. -/
theorem deposition_alignment_keeps_pending_growth_held (p : Progress) (growthComplete : Bool)
    (reading : calibrationReady p .depositor) :
    depositionChamberHeld (advance p .depositor) growthComplete = !growthComplete := by
  change p.deposition.val = 2 at reading
  have aligned : (advance p .depositor).deposition.val = 3 := by
    change (p.deposition.val + 1) % 4 = 3
    simp [reading]
  simp [depositionChamberHeld, mounted, aligned]

theorem deposition_completed_hold_agrees (p : Progress) :
    depositionChamberHeld p true = hasCalibrationHold p .depositor := by
  by_cases idle : p.deposition.val = 0 <;>
    simp [depositionChamberHeld, hasCalibrationHold, mounted, idle]

/-- Monitoring has no capacity or foreign-fixture dependency and changes no
    holds. A wafer can be monitored even while its calibration target is held. -/
theorem calibration_monitor_preserves_holds (p : Progress) (operator other : Operator)
    (growthComplete : Bool)
    (monitoring : match operator with
      | .lithographer => p.lithography.val = 1
      | .depositor => p.deposition.val = 1
      | .etcher => p.etch.val = 1) :
    refusal false p operator = none ∧
    hasCalibrationHold (advance p operator) other = hasCalibrationHold p other ∧
    depositionChamberHeld (advance p operator) growthComplete =
      depositionChamberHeld p growthComplete := by
  cases operator with
  | lithographer =>
    have current : p.lithography = 1 := Fin.ext monitoring
    cases other <;> simp [refusal, hasCalibrationHold, depositionChamberHeld, mounted,
      advance, current]
  | depositor =>
    have current : p.deposition = 1 := Fin.ext monitoring
    cases other <;> simp [refusal, hasCalibrationHold, depositionChamberHeld, mounted,
      advance, current]
  | etcher =>
    have current : p.etch = 1 := Fin.ext monitoring
    cases other <;> simp [refusal, hasCalibrationHold, depositionChamberHeld, mounted,
      advance, current]

/-- Alignment breaks the calibration cycle while the CVD chamber is
    still running. The stepper can mount a wafer immediately, and after
    growth finishes the etcher can take its stress reading. -/
theorem exposure_fits_after_alignment_during_growth (p : Progress)
    (unloaded : p.lithography.val = 0)
    (alignment : calibrationReady p .depositor)
    (etchRead : calibrationReady p .etcher) :
    let aligned := advance p .depositor
    let exposed := advance aligned .lithographer
    calibrationAdmission false aligned .lithographer = none ∧
      calibrationHolds exposed = 2 ∧
      depositionChamberHeld exposed false = true ∧
      depositionChamberHeld exposed true = false ∧
      refusal false exposed .etcher = none := by
  cases p with
  | mk litho dep etch =>
    have start : litho = 0 := Fin.ext unloaded
    have rate : dep = 2 := Fin.ext alignment
    have sampled : etch = 2 := Fin.ext etchRead
    subst litho
    subst dep
    subst etch
    decide

/-- Pattern transfer on the lithographer's wafer needs the same chamber
    that an uncalibrated reactive-etch wafer would still hold. -/
theorem pattern_transfer_requires_unloaded_etch (p : Progress)
    (profileDone : p.lithography.val = 3) :
    refusal false p .lithographer = none ↔ hasCalibrationHold p .etcher = false := by
  cases p with
  | mk litho dep etch =>
    revert litho dep etch profileDone
    decide

/-- Following OPC, the pattern wafer never occupies the stepper or adds a
    calibration hold. It blocks reactive etch exactly during its own hold of
    the etch chamber. Deposition's operations may proceed independently. -/
theorem pattern_custody_preserves_other_admissions (p : Progress)
    (profileDone : 3 ≤ p.lithography.val) :
    calibrationHolds p = calibrationHolds { p with lithography := 3 } ∧
      refusal false p .depositor = refusal false { p with lithography := 3 } .depositor ∧
      refusal false p .etcher =
        if p.lithography.val = 4 ∧ p.etch.val = 0 then some .instrumentHeld
        else refusal false { p with lithography := 3 } .etcher := by
  cases p with
  | mk litho dep etch =>
    revert litho dep etch profileDone
    decide

private theorem deposition_path_after_profile (path : Path (calibrationAdmission false) s steps t)
    (afterProfile : 3 ≤ s.lithography.val) (lithography : Fin 6) (profileDone : 3 ≤ lithography.val)
    (depositionOnly : ∀ op ∈ steps, op = .depositor) :
    Path (calibrationAdmission false)
      { s with lithography := lithography } steps { t with lithography := lithography } := by
  have sameAdmission : ∀ (l l' : Fin 6) (d e : Fin 4), 3 ≤ l.val → 3 ≤ l'.val →
      calibrationAdmission false ⟨l, d, e⟩ .depositor =
      calibrationAdmission false ⟨l', d, e⟩ .depositor := by decide
  induction path with
  | nil p => exact .nil _
  | @step p _ rest op admitted _ ih =>
    have dep := depositionOnly op (by simp)
    subst op
    have admitted' : calibrationAdmission false
        { p with lithography := lithography } .depositor = none := by
      cases p with
      | mk l d e => exact (sameAdmission l lithography d e afterProfile profileDone).symm.trans admitted
    exact .step .depositor admitted' (ih afterProfile
      (fun op member => depositionOnly op (List.mem_cons_of_mem _ member)))

private theorem pattern_window_operations (path : Path (calibrationAdmission false) s steps t)
    (held : s.lithography = 4) (free : hasCalibrationHold s .etcher = false)
    (beforeInspection : .lithographer ∉ steps) : ∀ op ∈ steps, op = .depositor := by
  have etchDenied : ∀ d e : Fin 4, mounted e.val = false →
      calibrationAdmission false ⟨4, d, e⟩ .etcher ≠ none := by decide
  induction path with
  | nil p => simp
  | @step p _ rest op admitted _ ih =>
    have dep : op = .depositor := by
      cases op with
      | lithographer => exact False.elim (beforeInspection (by simp))
      | depositor => rfl
      | etcher =>
        cases p with
        | mk l d e =>
          change l = 4 at held
          subst l
          exact False.elim (etchDenied d e free admitted)
    subst op
    intro op member
    rcases List.mem_cons.mp member with rfl | later
    · rfl
    · exact ih held free (fun present => beforeInspection (List.mem_cons_of_mem _ present)) op later

/-- With the etch chamber free when pattern transfer begins, the legal
    operations up to inspection are exactly the deposition operations which
    are legal in the same interval with pattern transfer deferred. -/
theorem pattern_window_iff (d e : Fin 4) (t : Progress)
    (free : mounted e.val = false) (beforeInspection : .lithographer ∉ steps) :
    Path (calibrationAdmission false) ⟨4, d, e⟩ steps { t with lithography := 4 } ↔
      Path (calibrationAdmission false) ⟨3, d, e⟩ steps { t with lithography := 3 } ∧
      (∀ op ∈ steps, op = .depositor) := by
  constructor
  · intro path
    have depositionOnly := pattern_window_operations path rfl free beforeInspection
    exact ⟨deposition_path_after_profile path (by change 3 ≤ 4; decide) 3 (by decide) depositionOnly,
      depositionOnly⟩
  · rintro ⟨path, depositionOnly⟩
    exact deposition_path_after_profile path (by change 3 ≤ 3; decide) 4 (by decide) depositionOnly

/-- In the fault-free first pass, insert pattern transfer and inspection
    around any admitted deposition interval after OPC, with the etch chamber
    free at the start. Neither boundary removes a deposition operation. -/
theorem pattern_window_preserves_deposition (path : Path (calibrationAdmission false) s steps t)
    (afterProfile : s.lithography = 3) (free : hasCalibrationHold s .etcher = false)
    (depositionOnly : ∀ op ∈ steps, op = .depositor) :
    Path (calibrationAdmission false) s
      (.lithographer :: (steps ++ [.lithographer])) { t with lithography := 5 } := by
  have opens : ∀ d e : Fin 4, mounted e.val = false →
      calibrationAdmission false ⟨3, d, e⟩ .lithographer = none := by decide
  have closes : ∀ d e : Fin 4,
      calibrationAdmission false ⟨4, d, e⟩ .lithographer = none := by decide
  have loaded : advance s .lithographer = { s with lithography := 4 } := by
    cases s with
    | mk l d e =>
      change l = 3 at afterProfile
      subst l
      rfl
  have startPattern : calibrationAdmission false s .lithographer = none := by
    cases s with
    | mk l d e =>
      change l = 3 at afterProfile
      subst l
      exact opens d e free
  have profileDone : 3 ≤ s.lithography.val := by rw [afterProfile]; decide
  have during := deposition_path_after_profile path profileDone 4 (by decide) depositionOnly
  refine .step .lithographer startPattern ?_
  rw [loaded]
  have inspected : Path (calibrationAdmission false) { t with lithography := 4 }
      [.lithographer] { t with lithography := 5 } :=
    .step .lithographer (closes t.deposition t.etch) (.nil _)
  have append {p q r a b} (left : Path (calibrationAdmission false) p a q)
      (right : Path (calibrationAdmission false) q b r) :
      Path (calibrationAdmission false) p (a ++ b) r := by
    induction left with
    | nil => exact right
    | step op admitted _ ih => exact .step op admitted (ih right)
  exact append during inspected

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

inductive Path (reference : Bool) : Progress → List Check → Progress → Prop where
  | nil (s) : Path reference s [] s
  | step {s t steps} (op) : refusal reference s op = none →
      Path reference (advance s op) steps t → Path reference s (op :: steps) t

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

private theorem blocked_path (path : Path reference s steps t) :
    blocked s = true → blocked t = true := by
  induction path with
  | nil => exact id
  | step op allowed _ ih => exact fun stuck => ih (blocked_stays reference _ op stuck allowed)

private theorem finish_of_available (reference : Bool) (s : Progress)
    (available : blocked s = false) : ∃ steps, Path reference s steps finished := by
  by_cases done : s = finished
  · subst s; exact ⟨[], .nil _⟩
  · have step (op : Check) (safe : safeMove reference s op) :
      ∃ steps, Path reference s steps finished := by
      obtain ⟨steps, finish⟩ := finish_of_available reference (advance s op) safe.2.1
      exact ⟨op :: steps, .step op safe.1 finish⟩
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
    (∃ steps, Path reference s steps finished) ↔ blocked s = false := by
  constructor
  · rintro ⟨_, path⟩
    cases h : blocked s with
    | false => rfl
    | true => exact Bool.noConfusion (blocked_path path h)
  · exact finish_of_available reference s

/-- Holding both fixtures blocks completion. An admission rule need only
    prevent such a hold; every other legal next operation still can finish. -/
theorem next_can_finish (reference : Bool) (s : Progress) (op : Check) :
    (refusal reference s op = none ∧ ∃ steps, Path reference (advance s op) steps finished) ↔
    (refusal reference s op = none ∧ blocked (advance s op) = false) := by
  rw [finishes_iff]

private def Check.usesStage : Check → Bool
  | .film | .uniformity => false
  | _ => true

private def stageOrders : List (List Check) :=
  let cd := [Check.cd]
  let thickness := [Check.verify, Check.datum]
  let reference := [Check.mount, Check.overlay]
  [cd ++ thickness ++ reference, cd ++ reference ++ thickness,
    thickness ++ cd ++ reference, thickness ++ reference ++ cd,
    reference ++ cd ++ thickness, reference ++ thickness ++ cd]

private def remainingStageOrders (s : Progress) : List (List Check) :=
  let done := s.verification.val + s.alignment.val + s.cd.toNat
  stageOrders.filterMap fun word =>
    let before := (word.take done).foldl advance start
    if before.verification = s.verification ∧ before.alignment = s.alignment ∧ before.cd = s.cd then
      some (word.drop done)
    else none

private theorem stage_order_step (reference : Bool) (s : Progress) (op : Check)
    (allowed : refusal reference s op = none) (suffix : List Check)
    (member : suffix ∈ remainingStageOrders (advance s op)) :
    (if op.usesStage then op :: suffix else suffix) ∈ remainingStageOrders s := by
  have all : ∀ (v a : Fin 3) (cd film uniformity : Bool),
      refusal reference ⟨v, a, cd, film, uniformity⟩ op = none →
      (remainingStageOrders (advance ⟨v, a, cd, film, uniformity⟩ op)).all
        (fun tail => decide ((if op.usesStage then op :: tail else tail) ∈
          remainingStageOrders ⟨v, a, cd, film, uniformity⟩)) = true := by
    cases reference <;> cases op <;> decide
  cases s with
  | mk v a cd film uniformity =>
    simpa using List.all_eq_true.mp (all v a cd film uniformity allowed) suffix member

private theorem stage_order_remainder (path : Path reference s steps t)
    (done : t = finished) : steps.filter Check.usesStage ∈ remainingStageOrders s := by
  induction path with
  | nil s => subst s; decide
  | step op allowed _ ih =>
    simpa only [List.filter_cons] using stage_order_step _ _ op allowed _ (ih done)

/-- The projection of all completed fault-free finishing paths onto stage
operations consists of exactly the six orders of CD, thickness through datum,
and mount through overlay. -/
theorem finishing_stage_orders (reference : Bool) (stage : List Check) :
    stage ∈ stageOrders ↔
      ∃ steps, Path reference start steps finished ∧ steps.filter Check.usesStage = stage := by
  constructor
  · intro allowed
    refine ⟨stage ++ [.film, .uniformity], ?_, ?_⟩
    · simp [stageOrders] at allowed
      rcases allowed with h | h | h | h | h | h <;> subst stage <;> cases reference <;>
        repeat (first | exact Path.nil _ | (apply Path.step <;> try decide))
    · simp [stageOrders] at allowed
      rcases allowed with h | h | h | h | h | h <;> subst stage <;> decide
  · rintro ⟨steps, path, rfl⟩
    have orders : remainingStageOrders start = stageOrders := by decide
    simpa only [orders] using stage_order_remainder path rfl

/-- Neither inspection needs the stage after the reference overlay.
An independent operation preserves both admissions and commutes with the
inspection's progress update. -/
theorem inspection_commutes (reference : Bool) (s : Progress) (inspection op : Check)
    (independent : inspection.usesStage = false ∧ op ≠ inspection ∧ op ≠ .mount ∧ op ≠ .overlay) :
    refusal reference (advance s op) inspection = refusal reference s inspection ∧
      refusal reference (advance s inspection) op = refusal reference s op ∧
      advance (advance s op) inspection = advance (advance s inspection) op := by
  cases inspection <;> cases op <;> simp_all [Check.usesStage] <;> exact ⟨rfl, rfl, rfl⟩

private theorem inspection_step_swap (reference : Bool) (s : Progress)
    (inspection op : Check) (tail : List Check) (t : Progress)
    (independent : inspection.usesStage = false ∧ op ≠ inspection ∧ op ≠ .mount ∧ op ≠ .overlay) :
    Path reference s (op :: inspection :: tail) t ↔
      Path reference s (inspection :: op :: tail) t := by
  obtain ⟨inspectionRefusal, otherRefusal, sameProgress⟩ :=
    inspection_commutes reference s inspection op independent
  constructor
  · intro path
    cases path with
    | step _ otherAllowed afterOther =>
      cases afterOther with
      | step _ inspectionAllowed rest =>
        rw [inspectionRefusal] at inspectionAllowed
        rw [← otherRefusal] at otherAllowed
        exact .step inspection inspectionAllowed (.step op otherAllowed (sameProgress ▸ rest))
  · intro path
    cases path with
    | step _ inspectionAllowed afterInspection =>
      cases afterInspection with
      | step _ otherAllowed rest =>
        rw [← inspectionRefusal] at inspectionAllowed
        rw [otherRefusal] at otherAllowed
        exact .step op otherAllowed (.step inspection inspectionAllowed (sameProgress.symm ▸ rest))

/-- Moving a spot check across any sequence of independent operations preserves
admission and the final state. Mount and overlay change the reference evidence
and therefore delimit the region in which this reordering is valid. -/
theorem inspection_interleaves (reference : Bool) (s : Progress) (inspection : Check)
    (work tail : List Check) (t : Progress) (spot : inspection.usesStage = false)
    (independent : ∀ op ∈ work, op ≠ inspection ∧ op ≠ .mount ∧ op ≠ .overlay) :
    Path reference s (work ++ inspection :: tail) t ↔
      Path reference s (inspection :: (work ++ tail)) t := by
  induction work generalizing s with
  | nil => rfl
  | cons op work ih =>
    have later : ∀ other ∈ work, other ≠ inspection ∧ other ≠ .mount ∧ other ≠ .overlay :=
      fun other member => independent other (List.mem_cons_of_mem _ member)
    have swap := inspection_step_swap reference s inspection op (work ++ tail) t
      ⟨spot, independent op (List.mem_cons_self ..)⟩
    constructor
    · intro path
      cases path with
      | step _ allowed rest =>
        exact swap.mp (.step op allowed ((ih _ later).mp rest))
    · intro path
      cases swap.mpr path with
      | step _ allowed rest =>
        exact .step op allowed ((ih _ later).mpr rest)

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
