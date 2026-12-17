import EPFOriginalOrderIndex

set_option autoImplicit false

/-!
The 15M application must permit its etcher to exit while the measurement
notification remains unread. This is an intentional weakening of one source
precedence, not an equivalence of the old and new globals. The existing
source-order semantics are used directly; no order oracle is assumed equal.

The closure block contains real producer EOF messages. They are not a receipt
acknowledgment for the outstanding notification. The actual reader retains its
Endpoint and drains Notice before NoticeClosed in its exit localside. This
source-order proof does not extract that Rust localside or prove arbitrary
runtime executions. Original actual-Wasm cases and complete audits are required.
-/
namespace ChoreoFix.EtchNoticeExit

open Hibana.EndpointDelegation Hibana.EPFOriginalOrderIndex

def original (release notice measurement closure : Source) : Source :=
  .seq release (.seq notice (.par measurement closure))

def independent (release notice measurement closure : Source) : Source :=
  .seq release (.par (.seq notice measurement) closure)

def noticeToClosure (release notice measurement : Source) (first second : Nat) : Prop :=
  release.eventCount ≤ first ∧ first < release.eventCount + notice.eventCount ∧
    release.eventCount + notice.eventCount + measurement.eventCount ≤ second

instance (release notice measurement : Source) (first second : Nat) :
    Decidable (noticeToClosure release notice measurement first second) :=
  inferInstanceAs (Decidable (_ ∧ _ ∧ _))

theorem same_event_count (release notice measurement closure : Source) :
    (independent release notice measurement closure).eventCount =
      (original release notice measurement closure).eventCount := by
  simp only [independent, original, Source.eventCount]
  omega

/-- Every prior order requirement remains identical except Notice-to-Closure.
This includes the original internal ordering of all four arbitrary blocks. -/
theorem exact_precedence_change (release notice measurement closure : Source)
    (first second : Nat) (forward : first < second) :
    sourceWalk (independent release notice measurement closure) first second =
      (sourceWalk (original release notice measurement closure) first second &&
        !decide (noticeToClosure release notice measurement first second)) := by
  have noticePositive : 0 < notice.eventCount := by
    have positive := width_positive (sourceLayout notice)
    simpa only [source_layout_has_every_original_literal] using positive
  have measurementPositive : 0 < measurement.eventCount := by
    have positive := width_positive (sourceLayout measurement)
    simpa only [source_layout_has_every_original_literal] using positive
  have combinedPositive : 0 < notice.eventCount + measurement.eventCount := by omega
  have shiftLt (value base length : Nat) (positive : 0 < length) :
      (value - base < length) ↔ value < base + length := by omega
  have shiftLe (value base length : Nat) (positive : 0 < length) :
      (length ≤ value - base) ↔ base + length ≤ value := by omega
  have leNotLt (left right : Nat) : (left ≤ right) ↔ ¬ right < left := by omega
  by_cases secondRelease : second < release.eventCount <;>
    by_cases firstRelease : first < release.eventCount <;>
    by_cases secondNotice : second < release.eventCount + notice.eventCount <;>
    by_cases firstNotice : first < release.eventCount + notice.eventCount <;>
    by_cases secondMeasurement :
      second < release.eventCount + (notice.eventCount + measurement.eventCount) <;>
    by_cases firstMeasurement :
      first < release.eventCount + (notice.eventCount + measurement.eventCount) <;>
    first
    | omega
    | simp (disch := omega) [*, independent, original, sourceWalk,
        Source.eventCount, noticeToClosure, Nat.sub_sub, Nat.add_assoc, -Nat.not_lt]

/-- The same result in the existing Hibana source-order semantics. -/
theorem exact_source_before_change (release notice measurement closure : Source)
    (first second : Nat) (forward : first < second) :
    (independent release notice measurement closure).before first second =
      ((original release notice measurement closure).before first second &&
        !decide (noticeToClosure release notice measurement first second)) := by
  rw [← literal_source_walk_is_existing_source_before
    (independent release notice measurement closure) first second forward]
  rw [← literal_source_walk_is_existing_source_before
    (original release notice measurement closure) first second forward]
  exact exact_precedence_change release notice measurement closure first second forward

def respects (source : Source) (position : Nat → Nat) : Prop :=
  ∀ first second, first < second → second < source.eventCount →
    sourceWalk source first second = true → position first < position second

/-- The expanded global preserves every execution order admitted by the old
source. Additional legal orders must still satisfy all remaining precedences. -/
theorem old_orders_remain_legal (release notice measurement closure : Source)
    (position : Nat → Nat)
    (oldOrder : respects (original release notice measurement closure) position) :
    respects (independent release notice measurement closure) position := by
  intro first second forward inside required
  have inOriginal : second < (original release notice measurement closure).eventCount := by
    simpa only [same_event_count] using inside
  rw [exact_precedence_change release notice measurement closure first second forward]
    at required
  exact oldOrder first second forward inOriginal (Bool.and_eq_true_iff.mp required).1

end ChoreoFix.EtchNoticeExit
