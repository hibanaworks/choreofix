# Effect admission

The `endpoint-handoff/` Cargo package contains executable Rust tests and
fixtures. The Lean theorems are in the `.lean` files in this directory.

## Closing an etcher with an unread measurement notice

[EtchNoticeExit.lean](EtchNoticeExit.lean) checks the application source change
from `seq(R, seq(N, par(M, C)))` to `seq(R, par(seq(N, M), C))`, where R is
ReleaseEtch, N is EtchNotice, M is measurement and reader closure, and C is
the existing producer-closure block. It uses the existing Hibana Source and
EPFOriginalOrderIndex sourceWalk, and explicitly connects the result to
Source.before. For arbitrary blocks it preserves event count and every source
precedence except N-to-C; every old legal order remains legal. This is an
intentional relaxation, not an equivalence of the two globals.

EtchNoticeClosed is producer EOF, not acknowledgement that the reader consumed
Notice. The actual MET7 localside still sends Notice before it receives
EtchReleaseClosed and sends NoticeClosed. The reader still drains Notice before
NoticeClosed, and the final parallel join and Endpoint return barriers remain.
The source proof does not extract these Rust localsides or establish arbitrary
runtime execution. The original actual-Wasm unread-notice, early-measurement,
measurement-before-exit and full-capture/effect checks remain required.

The proof imports EPFOriginalOrderIndex from the sibling hibana-epf/proofs
directory and that module's Hibana EndpointOwnership dependency. Its fresh Lean
4.30.0 compilation and original all-declaration compiled-axiom audit passed
before the application edit; receipts are in evidence/etch-notice-proof09.
The audit found no added axioms and verified all 95 imported objects unchanged.

## Final status after a public reader returns its Endpoint

[ResultClosure.lean](ResultClosure.lean) checks the receipt predicate for both
existing closure placements: a retained reader receives the producer's final
status before returning, or the metadata owner receives it on the same returned
Endpoint. For arbitrary read histories satisfying its source-lifetime premise,
the actual recipient bindings preserve completion of all accepted reads before
return and final status. It also proves that a universal EOF-before-return filter
rejects every metadata-owner continuation, and that a wrong recipient is rejected.

Source-lifetime correspondence is an explicit premise, checked separately
against the source and receipts. This is not a Rust extraction or a theorem that
EPF acceptance alone orders arbitrary batched journal rows. EPF checks the actual
source/transfer history; the existing requested-publication checker binds read
requests and replies. Reader closure and producer status remain distinct. The
actual FIFO bytes, unmatched reads, true empty EOF, status propagation and full
frame accounting remain checked by the production auditor. No second ownership
history or application progress state is introduced.

In the current source Dose retains its reader through final status. Profile,
Exposure and Pattern return their Endpoints before the metadata owner receives it.
Those placements predate EtchNoticeExit. Fresh Lean4.30 compilation and the
original all-declaration compiled-axiom audit passed before the production
predicate edit; see evidence/result-closure-proof02. Run
`lean +leanprover/lean4:v4.30.0 proofs/ResultClosure.lean` to check it independently.

## Completing the first fabrication pass in 15M and 15H

[FabricationProgress.lean](FabricationProgress.lean) models the five, three
and three serial calls made by the three fabricators before reporting. In
`finishes_iff` a state has a path to completion exactly when the three
fabricators do not all still hold their initial instruments. Consequently
`next_can_finish` characterizes every enabled choice that leaves a completing
suffix. `two_calibration_holds_exact` proves that a two-hold admission rule
accepts exactly the legal prefixes with a completing suffix, preserving
each prefix's full operation order. `calibration_prefix_completes` gives a
completion that obeys the same rule. `any_two_loads_start` allows every ordered
pair of distinct fabricators to mount before either calibrates. A hold covers
the interval between mounting and cross-calibration.
In 15H, `two_slot_prefix_can_finish` proves that every reachable prefix
admits a completion under the two physical wafer slots.

With two calibration holds, `two_holds_choose_calibration_by_target` identifies
the unique holder whose target instrument is unloaded. That holder can
release first once its monitor read succeeds.
`third_mount_requires_the_calibration_target` identifies the third requested
instrument with that holder's calibration target.
`calibration_admission_at_sensor_read` proves that the unloaded target is
exactly the condition for admission at that point in the first-pass model.

`fresh_calibration_load_fits` gives the local capacity rule even after an
earlier calibration. An operator without a current hold can start a new
physical load while preserving the two-hold limit exactly when fewer than
two holds exist. The 15M `two-wafers` capture exercises one such reentry.
`waiting_calibration_can_obtain_capacity` shows how to free a slot when both
are occupied. The holder with an unloaded calibration target needs at most
one monitor read before calibration, and the other holder keeps its instrument.
The resulting state admits a fresh load or reload in this physical model.
Endpoint grants and their lifetimes still have to implement this rule.
`calibration_retry_preserves_capacity_and_completion` extends the first-pass
path with admitted failed attempts that retain the same wafer state. Such
attempts preserve both the two-hold bound and a completing suffix.

For a loaded CVD chamber in 15M, `deposition_release_requires_both` models
reuse after the growth effect and the alignment of that load have completed.
`deposition_alignment_keeps_pending_growth_held` covers alignment completing
while growth is pending. `deposition_completed_hold_agrees` recovers the
first-pass hold rule when growth has completed.
`exposure_fits_after_alignment_during_growth` allows the idle stepper to
mount a wafer as soon as alignment finishes. The etcher can take its stress
reading after growth completes. The common simulator checks these orders and
the resulting receipts. The real WASI regression checks whether the production
projection allows the same overlap.

`pattern_transfer_requires_unloaded_etch` and
`pattern_custody_preserves_other_admissions` give the first-pass chamber
boundary. After OPC, the pattern wafer may use the etch chamber when the
reactive-etch wafer has released it. Its pattern-to-inspection hold leaves
deposition admission and the number of unfinished calibrations unchanged.
The finite schedule comparison reconstructs the original effect orders from
that chamber interval and the remaining calibration orders.
`pattern_window_iff` proves that, until inspection, the pattern wafer excludes
reactive etch and preserves every admitted deposition sequence. The reverse
direction removes the pattern hold from the same sequence.
`pattern_window_preserves_deposition` inserts the transfer and inspection
around any such interval. These theorems use the fault-free first-pass state
and apply to entire paths. The production Endpoint binding still needs to
enforce the chamber interval.

For 15M rework, `rework_fixture_order_iff` relates fixture exclusivity to
five cases identified by the order of the actual alignment, exposure, OPC,
reactive etch, and pattern starts. The proof applies to arbitrary logical
ordinals under the listed physical precedences and the release of CVD before
stress. It uses the actual pattern return as the end of that hold. The finite
comparison checks that rate, growth completion, and inspection of the old
pattern can all occur while every case remains available. Compiled projection
and Wasm validation are separate. [15M records](../analysis/15m-cross-calibration.json#L4504)

Run `lean +leanprover/lean4:v4.30.0 proofs/FabricationProgress.lean` to check
the proof. Adding `--run` before the file and `15M` or `15H` after it emits
the predicted result for all 9,240 schedules of that task, in order.
The resulting JSONL matched both common-simulator recordings byte for byte,
including the first refused call, its reason, and the 15H peak slot count.
The SHA-256 digests were
`1cdab224d4cb63bba444340811c4f4cf8cb8a6f01a6ed31006ed3287b48cfa95`
and `805722bad3ab2f2991f99b205d27c92a87bd15454ee3e0ea01b54f72e87e4c96`,
respectively. These results cover the serial first pass without injected faults.
Rework and shell execution require separate evidence.

After the deposition-rate read, `alignment_and_lithography_orders` identifies
when the next lithography call and depositor alignment can complete in either
serial order. Pattern transfer requires a free etch chamber. Endpoint monitoring
already holds it. Both leave the stepper available. The common simulator also
ran the calls with overlapping time intervals in both launch orders. With a
representative accepted prefix per reachable set of completed calls, 8 of 36
overlaps succeeded in 15M and 8 of 24 in 15H. All 60 outcomes matched the
serial-order criterion. The [individual observations](../analysis/wafer-alignment-intervals.jsonl)
record both calls' start and completion times in monotonic seconds, in launch
order. The two serial controls always list lithography first, then alignment first.
Reproduce the interval checks with
`.venv/bin/python -m unittest benchmark.tests.test_wafer_intervals.MountedInstruments.test_alignment_during_lithography`.
[15M records](../analysis/15m-cross-calibration.json)
and [15H records](../analysis/15h-wafer-evidence.json).

`etch_before_alignment` covers the fault-free 15H first-pass state after
pattern inspection with the deposited wafer still mounted. Reactive etch
and its rate reading can proceed. The stress reading becomes available when
alignment releases the CVD chamber. The current Wasm trials measure the
checkout's actual requests and effects separately.

`growth_and_profile_after_etch_stress` covers the 15H first-pass state
with exposure and reactive etch holding both wafer slots. The idle CVD
chamber can serve the stress reading. Completing it allows deposition
growth and the profile reading in either order.

`exposure_and_stress_after_alignment` covers the first-pass state with
deposition and reactive etch mounted and both rates measured. Alignment frees
the stepper and a wafer slot. Exposure and the stress reading then remain
available in either order. Both initial mount orders also completed in real
wash trials with measured overlap of those two effects.

The post-validation model starts after validation in 15M and after the
three contamination readings in 15H. Thickness verification holds the
metrology station until the reference-datum read uses the stepper. Mounting
the reference wafer holds the stepper until overlay measurement uses the
station. Both mounts can succeed, in either order, before either cross-read.
From that state neither cross-read can release its fixture. In 15H the film
and etch checks can still finish while both fixtures are held.

`ChoreoFix.Fabrication.Finish.next_can_finish` proves that a legal next
call has a completing suffix precisely when its result leaves at most
one of those holds active. This specifies the admission rule without
choosing which worker goes first. It concerns one fault-free serial
finishing pass. Applying the rule to issued Endpoints and checking their
transfer and return remains part of the application validation.

All 5,040 permutations of the seven finishing calls were compared for
each task. The model and the common simulator produce byte-identical
records, including the first refusal and its position. In 15M 62 orders
complete and 196 of 200 reachable prefixes can finish. In 15H 252 orders
complete and 864 of 960 reachable prefixes can finish. Every remaining
prefix in these matrices holds both finishing fixtures. Run the two
commands with either task ID to reproduce the records.

`finishing_stage_orders` characterizes the stage operations of every completed
path in this model. The three transactions are final CD, thickness verification
through datum, and reference mounting through overlay. All six permutations
are possible. `inspection_commutes` shows that, once the overlay
is available, the two inspections can proceed alongside each other and the
remaining stage operations. These claims concern the fault-free model.

```sh
lean +leanprover/lean4:v4.30.0 --run proofs/FabricationProgress.lean 15M finish
.venv/bin/python -m benchmark.tests.test_wafer_intervals 15M
```

## Grading terminal outcomes in 16H

[RolloutOutcome.lean](RolloutOutcome.lean) specifies the remainder of a
deployment after a verified test-migration failure, failed staging or initial
green smoke test, failed 33% or 66% sample, or passing 66% sample. The original simulator's deployment point
remains a separate measure. The proposed procedure grade accepts a completed
cutover or a correctly reported stop, as appropriate for the checkpoint.
Slots may be returned in either order on failure. Notifications to the six
peers can arrive in any order, and each peer may leave after its own notice.
At a failed staging or initial green smoke test the release engineer reports
failure before any canary slot is taken. At green, an observed release of
the standby environment is optional and may precede or follow that report.
The model assumes evidence for one run and the same deployment, including
authenticated message occurrences, real resource effects, and capture closure.
It does not check the earlier build and approval sequence. EPF observations
of Endpoint transfers do not measure traffic or remaining blue connections.

Use `lean +leanprover/lean4:v4.30.0 proofs/RolloutOutcome.lean` to check the
proof. With `--run`, pass two simulator `result.json` paths to compare every
effect receipt after dropping only the two clock fields. The
[matched trials](../analysis/16h-deployment-evidence.json) exercised this
entry point. Alternatively pass `--grade EVIDENCE.json` to evaluate normalized
terminal observations from either method. For example,
`{"checkpoint":"sample66Passed","terminal":null}` yields `unobserved`.
A complete but empty `terminal` array yields `nonconforming`. Only supply
a complete array when its provenance and completeness are established.
In the [16H real-agent trials](../analysis/16h-deployment-evidence.json), the
depth-1 migration failed, all six peers read the same failure receipt, and all
seven guests exited. Lean graded the 21 supplied terminal observations
`correctly stopped`. Removing just the backend developer's delivery yielded
`nonconforming`. EPF replay subsequently checked all 13,245 observations.
In the December 1 depth-2 trial, all six peers read the same 181-byte failure
receipt and the seven guests exited normally. Lean graded its 21 terminal
events `correctly stopped`. The full-run audit checked 15,283 observations
and 28 effects. The test migration preceded the security verdict.
At depth 0 the last canary sample passed. The recording did not measure traffic
transfer or the blue connection drain, so its physical outcome is `unobserved`.

To reproduce the depth-1 grade from the published observations, run from
the repository root:

```sh
input=$(mktemp)
jq '.live_v42.depth_1.terminal_procedure | {checkpoint,terminal}' \
  analysis/16h-deployment-evidence.json > "$input"
lean +leanprover/lean4:v4.30.0 --run proofs/RolloutOutcome.lean --grade "$input"
rm "$input"
```

To identify which QA suites ran after the test migration, extract the common
simulator score from the same trial. Each successful staging deployment names
the exact migration and suite receipts it used. The command checks their
participants, arguments, tested image pair and timestamps. Equal timestamps or
a missing receipt in the deployment's checks give `unobserved`. The report
measures the start of each suite against migration completion. The master's
QA request needs its own observation. Each line of input is one trial's score.

```sh
jq -ec '.outcomes[] | select(.kind == "guest_runtime") | .result.score' "$trial/result.json" |
  lean +leanprover/lean4:v4.30.0 --run proofs/RolloutOutcome.lean --staging-qa
```

The [five live 16H excerpts](../analysis/16h-staging-qa-receipts.json) retain
the original four score rows for each staging decision. Four runs used two
early suites each. One used two suites started after migration. All five
passed the common business score. Two failed during protocol shutdown.

```sh
jq -c '.trials[].score' analysis/16h-staging-qa-receipts.json |
  lean +leanprover/lean4:v4.30.0 --run proofs/RolloutOutcome.lean --staging-qa
```

The same observation limit applies to the lot dispositions in
[15M](../benchmark/descriptions/15M/description.md) and
[15H](../benchmark/descriptions/15H/description.md). After the integrator's
last instrument check, the task requires sending the lot decision to each of
three fabricators. In the common simulator, the 15M schedule produced 22
instrument receipts and the 15H schedule produced 25. Both scores changed
from incomplete to complete on the final etch uniformity reading with zero
violations and no messages sent. The schedules are in the existing
[cross-calibration](../benchmark/tests/test_wafer_cross_calibration.py) and
[rework](../benchmark/tests/test_wafer_rework.py) tests.
`no_tool_only_lot_disposition_grade` proves that a grader seeing only those
receipts cannot distinguish sending all three decisions from omitting them.
Report instrument completion from the original score. Assess communication
separately when the same run records the sending participant, lot, decision
and recipients for the method being evaluated.

Application verification uses native Endpoint tests, actual Wasm/ChoreoFS,
EPF and independent real-effect/scorer audits. ChoreoFix does not run Miri or
require an interpreter pass for each task. Memory-safety verification belongs
to Hibana and its runtime libraries; application-exposed library defects get
focused library regressions. Historical Miri results below describe only their
saved sources and are not current application gates.

`EffectAdmission.lean` specifies the data checks at the handoff case's physical
publication boundary. It proves, for arbitrary natural-valued targets, revisions
and contents, that publication requires both received requests, the verifier's
actual positive result, and the same current artifact. The equivalence also
checks that an exactly matching valid request is accepted. It uses Lean's kernel
with `propext`; there are no custom axioms or native evaluation.

Run with the Lean toolchain selected by the pinned Hibana proof package:

```sh
lean +leanprover/lean4:v4.30.0 proofs/EffectAdmission.lean
```

The [native case](../src/tasks/handoff) drives actual projected Endpoints and the
publication receiver. The receiver owns the repository mutably and has no await
between checking the requests and publishing. The model's natural values include
the decoded Rust `u64` values; it does not prove the Rust byte decoder.

This is the data-admission component of T4. The effect-to-receipt correspondence
is specified separately in `EffectReceipts.lean`; arbitrary host Rust remains
outside these proofs.

`endpoint-handoff/` compiles the same handoff, transport, bus and receiver sources
directly. It avoids instantiating unrelated task protocols during diagnosis and
does not contain a copied protocol, a replacement transport or a different runtime.
Its manifest resolves the same canonical sibling core/WASI sources and runtime
pin as the application; it is not another product checkout. The full application
tests remain a separate gate.

`regulatory_discovery` compiles the same 41 projected roles used by the
14M application and checks the exported file views. The separate
`regulatory_discovery_boundary` runner qualification drives the real
wash guests, exercising the four reanalysis choices, repeated rejection
and instrument failures. It checks each completed run with EPF and its
independent effect auditor.

```sh
cargo +stable test --manifest-path proofs/endpoint-handoff/Cargo.toml
```

The fixture uses hibana-runtime and an in-process transport. It checks
handoff after a failed candidate, further reconsideration, two-resource admission,
old approval, changed targets and arguments, and resuming a pending receive after
the missing request arrives. It is not a remote-network or model-call experiment.

B sends its final verification to A and returns R before A forwards that
verification to the publication receiver. A then uses R for the first publication
request while B uses S for the second. This transfer removes B's ability to
repeat its earlier R operations. The receiver continues to check both requests
against the actual verification and current artifact before publishing.

The native tests use the actual host event queue. They check application
behavior; they are not a claim of general memory safety for the libraries.

The actual 13M sources are also compiled directly by `tests/lab_quality.rs`.
Ordinary application tests execute all fourteen declared preparation, biological
input, synthesis and QC receiver conditions. The focused native fixture avoids
compiling unrelated task families during diagnosis; it does not replace those
application tests. Ownership/retry, actual argument substitution and receiver
cancellation remain native application obligations. A 589-event QC prefix does
not become stronger evidence for task correctness by interpreting it in Miri.
Its earlier interpreter records remain historical evidence, without imposing
another application qualification gate.

`tests/nested_choice.rs` checks that a nested choice neither previews nor consumes
a later receive before its visible predecessor. It uses the current dependency
pins and the application's actual transport.

`SourceOccurrences.lean` imports Hibana's actual `SourceOccurrenceExecution` and
proves that every executed point remains observed and that no dynamic source
point occurs twice. Its permitted axioms are `propext` and `Quot.sound`.
Build `Hibana.SourceOccurrenceTrace` in the selected Hibana proof package, then
check this module in that package's `lake env lean` environment. The module
introduces no runtime occurrence counter or effect ledger.

`EffectReceipts.lean` composes the same source execution with the receiver
contract. Each invocation consumes two actual resource receives since the
preceding invocation, compares their data with the actual verification and
current artifact, and publishes once if those checks pass. Independent source
actions and either receive order are permitted between invocations. The relation
is erased proof data; the application stores no occurrence IDs or effect ledger.

The proofs establish that every publication has both correctly bound source
receipts and matching data, that distinct resource roles require distinct
receipts, and that neither receipt can authorize a second publication. Receipt
uniqueness follows from Hibana's source execution; an injective effect assignment
is not assumed. `resources_and_effect_receipts_compose` applies custody to both
distinct resource roles and ties each request's sender to its resource. The two
custody histories must project to the same source word as the receiver trace.
It gives an authority bound for each resource, distinct receipts for the two
requests, and no receipt reuse across publications. The permitted axioms remain
`propext` and `Quot.sound`.

After building the pinned Hibana Lean package, check all three modules together:

```sh
export HIBANA_PROOFS=/path/to/pinned/hibana/proofs/lean
mkdir -p target/effect-proofs
export LEAN_PATH="$PWD/target/effect-proofs:$HIBANA_PROOFS/.lake/build/lib/lean"
for module in EffectAdmission SourceOccurrences EffectReceipts; do
  lean +leanprover/lean4:v4.30.0 -j 1 -R proofs \
    -o "target/effect-proofs/$module.olean" "proofs/$module.lean"
done
```

T3 reuses Hibana's `OwnedCallHistory`, `OccurrenceResourceCustody` and source
occurrence results under their binding and transport assumptions. A legitimate
request can remain executable after its sender drops its Endpoint; authorization
comes from that admitted operation. Requiring a live sender Endpoint at effect
time would incorrectly discard such pending work. Local errors neither undo an
effect nor authorize initial reissuance.

The adapter obligation is explicit: each modeled receive must be the actual
Endpoint receive used by the physical call, with its exact decoded arguments,
verification and current artifact. The theorem does not derive that obligation
from arbitrary Rust or an unqualified frame log. The native receiver tests cover
the concrete call path; qualification of the remaining receivers and their
projection/trace correspondence is still required. The artifact model covers
target, revision and contents; other simulator arguments need their own bindings.

The 6M fixture in `endpoint-handoff/tests/feature_delivery.rs` now uses the
whole delivery source and current receiver bodies. Its four review/test-order
combinations deliberately stop after preparation, once both actual test
definitions and review outcomes have arrived. This Rust completion boundary
does not claim whole-task protocol completion. The first review starts before
the other implementation finishes in all four cases. Two negative tests cover
four substitutions: the feature request, physical repository request's source
or target, and the TEST_ENV target. Rejection precedes the corresponding effect.
TEST_WRITER retains the same real TEST_ENV through both feature tests. The
whole source returns it after final CI; that final return is outside this prefix.
Previous receiver Miri results remain attached to their historical source.
Current Repository and CI behavior is checked by native/Wasm execution and
the independent source/effect audits, without another application Miri gate.

`feature_delivery_source.rs` checks the 768-event source with forbidden
long-running const evaluation and reads every projected row for all 16 requested
views (11 physical actors). `feature_delivery_data.rs` covers 54 merge-data
cases, including both actual requests, the exact approved candidate and the
previous integrated repository. These targets are explicit normal CI
requirements. Old preparation-only execution and CI source paths were removed.
Wasm guests, model-facing interface-change delivery and model qualification
remain required before counting the 6M port.

`feature_delivery_whole.rs` runs 20 whole native retry/merge/CI conditions and
18 substituted input/result cases against the same full source and production
receivers. It replaces the separate CI source and its activation messages.
`feature_delivery_ownership.rs` isolates eight Miri ownership paths using the
same production CI receiver and canonical CI source fragments: success,
ordinary failure followed by cancellation after actual authority return,
rejection before CI and rejection after CI, for both resource identities. Its
fixture-only outer choice explicitly informs conditional peers. It is not
another application implementation. Whole workflow/retry behavior and the
remaining metadata variants stay in the native matrix. No cases are omitted
from either declared domain. CI
results are tied to actual publication/test data and a later CI occurrence;
the common world exports the actual immutable test inputs for this comparison.
Miri does not establish whole-Wasm or whole-workflow conformance. An attempted
whole-source Miri run timed out and remains failed, separately from this
declared memory-boundary domain.

The manufacturing fixture has one native test entry:
`cargo +stable test --locked --manifest-path proofs/endpoint-handoff/Cargo.toml --test manufacturing`.
It imports the canonical global, WASI localsides and physical receivers, and drives
all 24 job orders plus early/late-first Busy/retry/switching and crossed-Ready schedules through
actual Endpoints and the real RPC queue. Its world data fixture and controlled
latencies are not an actual-Wasm or model experiment. The shared RPC borrow
boundary has a separate strict-provenance Miri test. Another Miri test runs the
actual lathe receiver across two runtimes and rejects four invalid wire payloads
before any effect. These do not certify all receiver paths, whole Wasm or host FFI.
The production binary does not compile
a second copy of these native tests.

`multi_round_discovery.rs` imports the production 14H global, data contract and
instrument receivers. Its clinical-owner fixture drives actual MASS and STUDY
Endpoint transfers across two runtimes. Four assay-verdict combinations finish;
four mixed-material variants stop before clinical execution. All eight conditions
pass native and strict-provenance Miri. Other scientific records are supplied
fixture data. The native host uses the real driver; Miri uses the existing
polling clock with the same hibana-runtime scope and receiver. This does not
certify host FFI, complete Wasm, models or the full task.

The study receiver's nine native conditions cover repeated routine/deep reviews,
both instruments held across a pending effect, and material/decision rejections.
Twelve cell conditions cover retests, exhausted response fixtures, replacement of
positive evidence, both actual instruments, purity lineage and retired sends.
Eight joined HPLC/study conditions add QC/purity/stability/documentation retries,
both deep-review tools and five actual material archives. The director receives
the complete actual outcome rather than reconstructing it from IDs. These five
receivers have 47 native fixture conditions; other scientific responses are supplied
values, not a complete common-world/Wasm execution.

The corrected evaluation source orders actual purity delivery before toxicity.
Actual Endpoint probes also retain independent bioassay/stability starts and a
real stability HPLC loan without starting bioassay. Earlier component qualification
passed 35 native functions; an integrated binary later passed 23 native tests.
All seven scientist localsides and startup are implemented. The current material
authority passes through each actual effect owner after formulation delivery.
Twelve source-bound actual-Wasm conditions pass the common world and EPF dynamic
interpretation, including a complete director retry across two scientific rounds.
They contain 192 effects and 106,584 capture records, with zero model calls.
The independent effect auditor now binds all 192 effects to 231 required,
EPF-checked receive commits and rejects 852 saved-record mutations. A separate
seven-model pilot completes thirteen effects and passes source, effect and
model-run audits. These are source-bound port results, not whole-core or
final all-family certification; see `benchmark/ports/14H.md` and its aggregate
`application-qualification-v1.json`.

An earlier combined Miri run was explicitly stopped while finishing the director
message. Although its cell function reached `ok`, the HPLC assignment and
process-end leak check did not finish. Its log, matching before/after hashes and
four subsequently changed original files remain under `purity-causality-v3/`.
Do not relabel that interrupted command or earlier cell/study results as current
full-source Miri success. The subsequent final-source invocation passes mass,
cells and joined HPLC/study: three functions and 28 component conditions,
including process-end leak checks. Its 920-file before/after manifests and
current-source recheck match. Peak memory is 1,371,602,944 bytes; the 3,719.49
interpreter seconds are not native performance data. Evidence is under
`round-matrix-v5/receiver-miri-v9/`. This is historical evidence; normal CI
now executes application receiver tests natively.

### 3M research-paper development

The actual 132-event whole-paper source projects all 13 roles. Nine native
functions cover whole three-author work, repeated factual/editorial rejection,
early archive attempts, changed evidence and missing final custody. Five
conditions call the real common world for all 95 effects. Each passes the
original score, complete EPF capture audit and unique request/effect/custody
correspondence. Forty-seven observation mutations are rejected. These are
scripted native participants, not Wasm or AI qualification.

The previous full-application Miri invocation was deliberately stopped. It is
not a success and is no longer a task acceptance requirement. The application
uses safe Rust; memory-safety checks belong to the libraries. The new native
checks retain the same original cases and assertions. Actual ChoreoFS/Wasm
command freedom, retries and live AI remain to implement and qualify; the port
count stays 29/48. See `benchmark/ports/3M.md` and the source-bound records under
`output/experiments/research-paper-3M-development-v1/`.
