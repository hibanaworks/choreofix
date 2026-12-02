import Lean.Data.Json

/- Terminal outcomes for 16H. Inputs concern one run and one deployment.
The checkpoint is an independently verified effect; the suffix begins after it.
Raw shell commands, private computation and exploratory work outside the suffix
are not milestones. Physical effects, actual report deliveries and guest exits
need independent evidence. An Endpoint loan alone is not a traffic shift. -/
namespace ChoreoFix.Rollout

inductive Checkpoint where
  | migrationFailed | stagingFailed | greenSmokeFailed | sample33Failed | sample66Failed | sample66Passed
  deriving DecidableEq, Repr, Lean.FromJson

inductive Outcome where
  | deployed | stopped
  deriving DecidableEq, Repr, Lean.FromJson

def outcome : Checkpoint → Outcome
  | .sample66Passed => .deployed
  | _ => .stopped

local instance {n : Nat} : Lean.FromJson (Fin n) where
  fromJson? j := do
    let i ← j.getNat?
    if h : i < n then return ⟨i, h⟩ else throw s!"index {i} out of range for {n} participants or slots"

/-- Send and delivery refer to the same authenticated message and occurrence.
`continuedDeployment` records further deployment work after a stop decision.
Slots are the three distinct rights for this deployment, peers the six named
recipients other than BUILD_MASTER. -/
inductive Event where
  | thirdSlot | allTrafficGreen | drainedBlue | releasedBlue
  | returned (slot : Fin 3) | releasedGreen | rolledBack | continuedDeployment
  | reportSent (o : Outcome) | reportDelivered (o : Outcome)
  | noticeSent (p : Fin 6) (o : Outcome) | noticeDelivered (p : Fin 6) (o : Outcome)
  | peerExited (p : Fin 6) | masterExited
  deriving DecidableEq, Repr, Lean.FromJson

open Event

/-- The originator of the outcome report is DB_ADMIN at a failed migration
and RELEASE_ENGINEER after a deployment check. Only reports of that outcome for
the observed artifact are admitted to its matching event constructor. -/
def edges (c : Checkpoint) : List (Event × Event) :=
  let o := outcome c
  let report := reportSent o
  let resourceEdges := match c with
    | .sample66Passed =>
      [(thirdSlot, allTrafficGreen), (allTrafficGreen, drainedBlue), (drainedBlue, releasedBlue)] ++
        (List.finRange 3).flatMap fun s => [(releasedBlue, returned s), (returned s, report)]
    | .migrationFailed | .stagingFailed | .greenSmokeFailed => []
    | .sample33Failed | .sample66Failed =>
      let slots : List (Fin 3) := if c = .sample33Failed then [0] else [0, 1]
      (slots.map fun s => (returned s, report)) ++ [(releasedGreen, report), (rolledBack, report)]
  resourceEdges ++ [(report, reportDelivered o)] ++
    (List.finRange 6).flatMap fun p =>
      [(reportDelivered o, noticeSent p o), (noticeSent p o, noticeDelivered p o),
       (noticeDelivered p o, peerExited p), (noticeSent p o, masterExited)]

/-- Each milestone is the first occurrence of its identified obligation.
Additional occurrences of irreversible resource operations must not be hidden
by the observation. Duplicate informational notices can be harmless. -/
def oneShot : Event → Bool
  | thirdSlot | allTrafficGreen | drainedBlue | releasedBlue | returned _ | releasedGreen
    | rolledBack | peerExited _ | masterExited => true
  | _ => false

/-- Peer indices denote frontend, backend, security, database, QA and release,
respectively. A repeat notice still has to occur during its actor's lifetime. -/
def ownerExit (c : Checkpoint) : Event → Option Event
  | reportSent _ => some (peerExited (if c = .migrationFailed then 3 else 5))
  | reportDelivered _ | noticeSent _ _ => some masterExited
  | noticeDelivered p _ => some (peerExited p)
  | releasedGreen => some (peerExited 5)
  | _ => none

def withinLifetime (c : Checkpoint) (xs : List Event) (e : Event) : Bool :=
  match ownerExit c e with
  | none => true
  | some last => (xs.takeWhile (· != last)).count e == xs.count e

/-- At the first green smoke test no canary slot has been taken. The release
engineer may relinquish green on failure. The task specifies a failed report
but no ordering between that report and relinquishing green. -/
def optionalMilestone (c : Checkpoint) (e : Event) : Bool :=
  c == .greenSmokeFailed && e == releasedGreen

def matchesTerminal (c : Checkpoint) (events : List Event) : Bool :=
  let deps := edges c
  events.all (fun e => (optionalMilestone c e || deps.any (fun (a, b) => a == e || b == e)) &&
    (!oneShot e || events.count e == 1) && withinLifetime c events e) &&
  deps.all (fun (a, b) => events.idxOf a < events.idxOf b && events.idxOf b < events.length)

/-- Declarative contract over a complete suffix from the selected checkpoint.
Every recorded action belongs to that outcome. Each physical one-shot action
occurs once. Every dependency has both endpoints in the specified order. -/
def Satisfies (c : Checkpoint) (xs : List Event) : Prop :=
  (∀ e ∈ xs, (optionalMilestone c e = true ∨ ∃ edge ∈ edges c, edge.1 = e ∨ edge.2 = e) ∧
    (oneShot e = false ∨ xs.count e = 1) ∧ withinLifetime c xs e = true) ∧
  ∀ edge ∈ edges c, xs.idxOf edge.1 < xs.idxOf edge.2 ∧ xs.idxOf edge.2 < xs.length

theorem matchesTerminal_iff (c : Checkpoint) (xs : List Event) :
    matchesTerminal c xs = true ↔ Satisfies c xs := by
  simp [matchesTerminal, Satisfies, List.all_eq_true, List.any_eq_true, and_assoc]

/-- None is an absent or incomplete terminal observation. An empty, completely
observed suffix is positive evidence that the required milestones did not occur. -/
def grade (c : Checkpoint) (complete : Option (List Event)) : Option Bool :=
  complete.map (matchesTerminal c)

theorem complete_grade_iff (c : Checkpoint) (obs : Option (List Event)) :
    grade c obs = some true ↔ ∃ events, obs = some events ∧ Satisfies c events := by
  cases obs <;> simp [grade, matchesTerminal_iff]

theorem required_order {c : Checkpoint} {xs : List Event} {a b : Event}
    (pass : matchesTerminal c xs = true) (dep : (a, b) ∈ edges c) :
    xs.idxOf a < xs.idxOf b ∧ xs.idxOf b < xs.length := by
  simp only [matchesTerminal, Bool.and_eq_true, List.all_eq_true] at pass
  simpa using pass.2 (a, b) dep

theorem all_peers_received_before_exiting {c : Checkpoint} {xs : List Event}
    (pass : matchesTerminal c xs = true) (p : Fin 6) :
    xs.idxOf (noticeDelivered p (outcome c)) < xs.idxOf (peerExited p) ∧
      xs.idxOf (peerExited p) < xs.length := by
  apply required_order pass
  simp only [edges, List.mem_append, List.mem_flatMap]
  exact Or.inr ⟨p, by simp, by simp⟩

theorem all_slots_returned_before_deployment_report {xs : List Event}
    (pass : matchesTerminal .sample66Passed xs = true) (s : Fin 3) :
    xs.idxOf (returned s) < xs.idxOf (reportSent .deployed) ∧
      xs.idxOf (reportSent .deployed) < xs.length := by
  apply required_order pass
  simp [edges, outcome, List.mem_flatMap]

theorem stopped_outcome_cannot_take_third_slot {c : Checkpoint} {xs : List Event}
    (stopped : outcome c = .stopped) (pass : matchesTerminal c xs = true) : thirdSlot ∉ xs := by
  intro present
  have allowed := ((matchesTerminal_iff ..).mp pass).1 _ present |>.1
  simp [optionalMilestone] at allowed
  have forbidden : ¬ ∃ edge ∈ edges c, edge.1 = thirdSlot ∨ edge.2 = thirdSlot := by
    cases c <;> first | contradiction | decide
  obtain ⟨a, b, edge, atSlot⟩ := allowed
  exact forbidden ⟨(a, b), edge, atSlot⟩

theorem no_additional_deployment {c : Checkpoint} {xs : List Event}
    (pass : matchesTerminal c xs = true) : continuedDeployment ∉ xs := by
  intro present
  simp only [matchesTerminal, Bool.and_eq_true, List.all_eq_true] at pass
  have allowed := (pass.1 continuedDeployment present).1.1
  have never : (edges c).any (fun (a, b) => a == continuedDeployment || b == continuedDeployment) = false := by
    cases c <;> decide
  simp [never, optionalMilestone] at allowed

private def finish (o : Outcome) (peers : List (Fin 6)) :=
  [reportSent o, reportDelivered o] ++
  peers.flatMap (fun p => [noticeSent p o, noticeDelivered p o, peerExited p]) ++ [masterExited]

private def deployed :=
  [thirdSlot, allTrafficGreen, drainedBlue, releasedBlue, returned 2, returned 1, returned 0] ++
    finish .deployed (List.finRange 6)

/-- The common tool journal erases the uninstrumented terminal actions. Its
retained receipts may include every tool argument and return value. -/
def toolView {Receipt Milestone : Type} (trace : List (Sum Receipt Milestone)) : List Receipt :=
  trace.filterMap fun | .inl r => some r | .inr _ => none

theorem invisible_suffix {Receipt Milestone : Type}
    (trace : List (Sum Receipt Milestone)) (suffix : List Milestone) :
    toolView (trace ++ suffix.map Sum.inr) = toolView trace := by
  simp [toolView, List.filterMap_map, Function.comp_def]

theorem no_receipt_only_grade {Receipt Milestone : Type} (history : List (Sum Receipt Milestone))
    (rule : List Milestone → Bool) (first second : List Milestone)
    (different : rule first ≠ rule second) :
    ¬ ∃ f : List Receipt → Bool, ∀ suffix : List Milestone,
      f (toolView (history ++ suffix.map Sum.inr)) = rule suffix := by
  rintro ⟨f, h⟩
  simp only [invisible_suffix] at h
  exact different ((h first).symm.trans (h second))

theorem no_tool_only_grade {Receipt : Type} (history : List (Sum Receipt Event)) :
    ¬ ∃ f : List Receipt → Bool, ∀ suffix : List Event,
      f (toolView (history ++ suffix.map Sum.inr)) = matchesTerminal .sample66Passed suffix :=
  no_receipt_only_grade history (matchesTerminal .sample66Passed) [] deployed (by decide)

/-- At the end of 15M and 15H, each entry denotes an actual disposition sent by
the integrator for this lot to one of the three fabricators. Instrument receipts
omit these sends. The original goal permits any recipient order. -/
theorem no_tool_only_lot_disposition_grade {Receipt : Type} (history : List (Sum Receipt (Fin 3))) :
    let sentToAll := fun sent : List (Fin 3) => (List.finRange 3).all (fun peer => sent.contains peer)
    ¬ ∃ f : List Receipt → Bool, ∀ sent : List (Fin 3),
      f (toolView (history ++ sent.map Sum.inr)) = sentToAll sent := by
  intro sentToAll
  exact no_receipt_only_grade history sentToAll [] (List.finRange 3) (by decide)

example : grade .sample66Passed none = none := rfl
example : matchesTerminal .migrationFailed (finish .stopped (List.finRange 6).reverse) = true := by decide
example : ∀ c ∈ [Checkpoint.stagingFailed, .greenSmokeFailed],
    matchesTerminal c (finish .stopped (List.finRange 6).reverse) = true ∧
    matchesTerminal c (returned 0 :: finish .stopped (List.finRange 6)) = false ∧
    matchesTerminal c (finish .deployed (List.finRange 6)) = false := by
  intro c h
  simp at h
  rcases h with rfl | rfl <;> decide
example : matchesTerminal .greenSmokeFailed
    ([reportSent .stopped, releasedGreen] ++ (finish .stopped (List.finRange 6)).tail) = true := by decide
example : matchesTerminal .greenSmokeFailed
    ((finish .stopped (List.finRange 6)) ++ [releasedGreen]) = false := by decide
example : matchesTerminal .sample66Failed
    ([rolledBack, returned 1, releasedGreen, returned 0] ++ finish .stopped (List.finRange 6)) = true := by decide
example : matchesTerminal .sample66Failed
    ([rolledBack, releasedGreen, returned 0] ++ finish .stopped (List.finRange 6)) = false := by decide

example : matchesTerminal .sample66Passed (deployed ++ [noticeSent 0 .deployed]) = false := by decide
example : matchesTerminal .migrationFailed
    ([reportSent .stopped, reportDelivered .stopped] ++
      (List.finRange 6).map (fun p => noticeSent p .stopped) ++ [masterExited] ++
      (List.finRange 6).reverse.flatMap (fun p => [noticeDelivered p .stopped, peerExited p])) = true := by decide

end ChoreoFix.Rollout

/-- Read the common simulator's public score in either saved run. Keep all
fields of every effect other than its two clocks. No EPF or participant data
are used in this comparison. -/
private def passingCanaryEffects (record : Lean.Json) : Except String (Array Lean.Json) := do
  let score ← record.getObjVal? "score"
  unless (← (← score.getObjVal? "complete").getBool?) do throw "deployment score is incomplete"
  unless (← (← score.getObjVal? "violations").getArr?).isEmpty do throw "scorer recorded violations"
  let effects ← (← score.getObjVal? "events").getArr?
  let some last := effects.back? | throw "no effect receipts"
  unless (← (← last.getObjVal? "tool").getStr?) == "run_smoke_tests" &&
      (← (← last.getObjVal? "agent").getStr?) == "RELEASE_ENGINEER" &&
      (← (← (← last.getObjVal? "args").getObjVal? "target").getStr?) == "canary_66" &&
      (← (← last.getObjVal? "success").getBool?) do throw "expected a passing 66% sample"
  effects.mapM fun e => do
    let _ ← (← e.getObjVal? "timestamp").getNum?
    let _ ← (← e.getObjVal? "completed_at").getNum?
    return .obj (((← e.getObj?).erase "timestamp").erase "completed_at")

/-- Use the two receipts named by each staging deployment. Exploratory and
repeated suites remain in the journal and cannot replace a named occurrence.
Input is the common simulator's score object, independent of the participant
interface. A clock tie cannot establish which operation happened first. -/
private def stagingQaOrder (score : Lean.Json) : Except String (Array Lean.Json) := do
  let events ← score.getObjValAs? (Array Lean.Json) "events"
  let mut receipts : Std.TreeMap Nat Lean.Json := ∅
  for e in events do
    let id ← (← e.getObjVal? "result").getObjValAs? Nat "receipt"
    if id == 0 then throw "simulator receipt zero"
    if receipts.contains id then throw s!"duplicate simulator receipt {id}"
    receipts := receipts.insert id e
  let mut deployments := #[]
  for e in events do
    unless (← e.getObjValAs? String "tool") == "deploy_to_env" do continue
    unless (← (← e.getObjVal? "args").getObjValAs? String "environment") == "STAGING_ENV" &&
        (← e.getObjValAs? Bool "success") do continue
    let stage ← e.getObjVal? "result"
    unless (← e.getObjValAs? String "agent") == "RELEASE_ENGINEER" &&
        (← stage.getObjValAs? String "environment") == "STAGING_ENV" do
      throw "staging receipt has the wrong participant or environment"
    let checks ← stage.getObjVal? "checks"
    let images ← stage.getObjVal? "artifacts"
    let _ ← images.getObjValAs? Nat "frontend_image"
    let _ ← images.getObjValAs? Nat "backend_image"
    let clock := fun (event : Lean.Json) (key : String) => do
      let value ← (← event.getObjVal? key).getNum?
      if value.mantissa < 0 then throw s!"negative simulator {key}"
      return (value.mantissa : Rat) / 10 ^ value.exponent
    let stageStart ← clock e "timestamp"
    if (← clock e "completed_at") < stageStart then
      throw "staging completed before it began"
    let receipt := fun (key tool agent : String) => do
      let id ← checks.getObjVal? key
      if id == .null then return none
      let some call := receipts.get? (← id.getNat?) | throw s!"missing {key} receipt {id}"
      let start ← clock call "timestamp"
      let finish ← clock call "completed_at"
      unless (← call.getObjValAs? String "tool") == tool &&
          (← call.getObjValAs? String "agent") == agent &&
          (← call.getObjValAs? Bool "success") && !(finish < start) && !(stageStart < finish) do
        throw s!"invalid {key} receipt {id} at staging"
      return some (call, start, finish)
    let migration ← receipt "migration" "run_db_migration" "DB_ADMIN"
    if let some (call, _, _) := migration then
      unless (← (← call.getObjVal? "args").getObjValAs? String "migration_type") ==
          "test_migration" do throw "staging refers to another migration type"
    let mut suites := #[]
    for (tool, suite) in [("run_integration_tests", "api_integration"), ("run_e2e_tests", "user_flows")] do
      let actual ← receipt tool tool "QA_ENGINEER"
      if let some (call, _, _) := actual then
        unless (← (← call.getObjVal? "result").getObjVal? "artifacts") == images &&
            (← (← call.getObjVal? "args").getObjValAs? String "suite") == suite do
          throw s!"{tool} refers to another suite or image pair"
      let order := match migration, actual with
        | some (_, _, finish), some (_, start, _) =>
          if finish < start then "after" else if start < finish then "before" else "unobserved"
        | _, _ => "unobserved"
      suites := suites.push (Lean.Json.mkObj [("suite", .str suite), ("receipt", ← checks.getObjVal? tool),
        ("started_relative_to_migration_completion", .str order)])
    deployments := deployments.push (Lean.Json.mkObj [("staging", ← stage.getObjVal? "receipt"),
      ("migration", ← checks.getObjVal? "migration"), ("suites", .arr suites)])
  return deployments

def main : List String → IO Unit
  | ["--staging-qa"] => do
    let input ← IO.getStdin
    let mut line ← input.getLine
    if line.isEmpty then throw (IO.userError "expected a simulator score on standard input")
    while !line.isEmpty do
      let rows ← IO.ofExcept (Lean.Json.parse line >>= stagingQaOrder)
      IO.println (Lean.Json.arr rows).compress
      line ← input.getLine
  | ["--grade", file] => do
    let record ← IO.ofExcept (Lean.Json.parse (← IO.FS.readFile file))
    let checkpoint ← IO.ofExcept (record.getObjValAs? ChoreoFix.Rollout.Checkpoint "checkpoint")
    let events ← IO.ofExcept (record.getObjValAs? (Option (List ChoreoFix.Rollout.Event)) "terminal")
    match ChoreoFix.Rollout.grade checkpoint events with
    | none => IO.println "unobserved"
    | some false => IO.println "nonconforming"
    | some true => IO.println (if ChoreoFix.Rollout.outcome checkpoint == .deployed then "deployed" else "correctly stopped")
  | [first, second] => do
    let a ← IO.ofExcept (Lean.Json.parse (← IO.FS.readFile first) >>= passingCanaryEffects)
    let b ← IO.ofExcept (Lean.Json.parse (← IO.FS.readFile second) >>= passingCanaryEffects)
    unless a == b do throw (IO.userError "the common effect receipts differ")
    IO.println s!"{a.size} matching effect receipts. Both deployment scores passed. Terminal procedure is unobserved by these receipts."
  | _ => throw (IO.userError "expected two saved result.json paths, --grade EVIDENCE.json, or --staging-qa with simulator scores on stdin")
