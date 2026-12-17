import Std

/- Receipt contract for a completed public reader whose Endpoint may be handed
back before the producer's final status. This does not replay ownership or
extract Rust. EPF supplies the actual source/transfer order; the existing
requested-publication checker supplies the completed-read prefix. The new
receipt predicate only binds the final receive actors to their actual sites.

Current 15M source: Dose retains its reader through the final status; Profile
and Exposure hand the same Endpoint to the metadata owner before that status.
These placements predate the separate EtchNoticeExit repair. -/
namespace ChoreoFix.ResultClosure

def recipientsMatch (atMetadata : Bool)
    (original metadata returnedActor eofActor : Nat) : Bool :=
  returnedActor == metadata &&
    eofActor == (if atMetadata then metadata else original)

theorem recipients_match_iff (atMetadata : Bool)
    (original metadata returnedActor eofActor : Nat) :
    recipientsMatch atMetadata original metadata returnedActor eofActor = true ↔
      returnedActor = metadata ∧
        eofActor = (if atMetadata then metadata else original) := by
  simp [recipientsMatch]

structure Lifetime where
  reads : List Nat
  readerClose : Nat
  returnPoll : Nat
  returnCommit : Nat
  eofCommit : Nat

/-- Order facts from the already checked source and read exchanges. The final
status is still received exactly where that source places it; reader closure
and producer status are distinct events. -/
def sourceLifetime (atMetadata : Bool) (b : Lifetime) : Prop :=
  (∀ read ∈ b.reads, read < b.readerClose) ∧
  b.readerClose < b.returnPoll ∧
  b.returnPoll < b.returnCommit ∧
  (if atMetadata then b.returnCommit < b.eofCommit
   else b.readerClose < b.eofCommit ∧ b.eofCommit < b.returnPoll)

theorem completed_reads_precede_return_and_final_status
    {atMetadata : Bool} {b : Lifetime} (source : sourceLifetime atMetadata b) :
    ∀ read ∈ b.reads, read < b.returnPoll ∧ read < b.eofCommit := by
  obtain ⟨reads, close, transfer, finalStatus⟩ := source
  intro read member
  have earlier := reads read member
  cases atMetadata <;> simp only [Bool.false_eq_true, if_false, if_true] at finalStatus
  · omega
  · omega

/-- The removed universal EOF-before-return filter rejects every valid
metadata-owner continuation. It is equivalent to choosing only the retained
reader topology, not to preserving completed-read or custody guarantees. -/
theorem old_eof_before_return_iff_retained_reader
    {atMetadata : Bool} {b : Lifetime} (source : sourceLifetime atMetadata b) :
    (b.eofCommit < b.returnPoll) ↔ atMetadata = false := by
  obtain ⟨_, _, transfer, finalStatus⟩ := source
  cases atMetadata <;> simp only [Bool.false_eq_true, if_false, if_true] at finalStatus
  · simp only [iff_true]
    exact finalStatus.2
  · constructor
    · intro earlier
      have impossible : False := by omega
      exact False.elim impossible
    · intro impossible
      cases impossible

theorem source_and_actual_recipients_preserve_closed_read_lifetime
    {atMetadata : Bool} {b : Lifetime}
    {original metadata returnedActor eofActor : Nat}
    (source : sourceLifetime atMetadata b)
    (received : recipientsMatch atMetadata original metadata returnedActor eofActor = true) :
    returnedActor = metadata ∧
      eofActor = (if atMetadata then metadata else original) ∧
      ∀ read ∈ b.reads, read < b.returnPoll ∧ read < b.eofCommit := by
  obtain ⟨returned, eof⟩ :=
    (recipients_match_iff atMetadata original metadata returnedActor eofActor).mp received
  exact ⟨returned, eof, completed_reads_precede_return_and_final_status source⟩

theorem wrong_final_receiver_is_rejected
    {atMetadata : Bool} {original metadata returnedActor eofActor : Nat}
    (wrong : eofActor ≠ (if atMetadata then metadata else original)) :
    recipientsMatch atMetadata original metadata returnedActor eofActor = false := by
  simp [recipientsMatch, wrong]

#print axioms recipients_match_iff
#print axioms completed_reads_precede_return_and_final_status
#print axioms old_eof_before_return_iff_retained_reader
#print axioms source_and_actual_recipients_preserve_closed_read_lifetime
#print axioms wrong_final_receiver_is_rejected

end ChoreoFix.ResultClosure
