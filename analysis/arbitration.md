# What the port lets an agent choose

Fork exclusivity answers whether two neighbors may eat together. It leaves open which neighbor may eat first. A protocol can guarantee exclusivity by fixing the winner and still remove legal behaviors from the original task. We evaluate these two properties separately.

## Work on a second part before inspection in 11M

The published 11M TraceFix model lets each worker choose either workstation first. After submitting the first part, that worker must receive the inspection result before starting its other job. The inspector can select among nonempty worker queues. [Upstream worker actions](https://github.com/Sensing-And-Reasoning/TraceFix/blob/36b4bd108fcd74f7efb17613aebbe3fdf55499a9/tracefix/pipeline/tests/fixtures/11M/Protocol_translated.tla#L55-L100) · [Inspector actions](https://github.com/Sensing-And-Reasoning/TraceFix/blob/36b4bd108fcd74f7efb17613aebbe3fdf55499a9/tracefix/pipeline/tests/fixtures/11M/Protocol_translated.tla#L1485-L1501)

In 28 of 30 ChoreoFix scripted Wasm runs, at least one worker finished its second job before inspection of its first job began. This occurred 52 times across the three workers. For example, A finished its beta part at 3.41 seconds, started its alpha job at 3.51, and finished it at 5.12. Inspection of the beta part started at 12.59. Both original parts had distinct artifact IDs. All 30 runs passed EPF replay, request and effect matching, and the common task score. In these 52 observations the first job used no cabinet tool. The data establish an additional execution order for this task. They do not measure comparative success rates or establish inclusion of every trace. [Case hashes, comparison rule and examples](11m-source-20261122.json)

The inspection results show a second choice within the same worker's jobs. In all 52 such pairs, the inspector **finished inspecting the later part before starting inspection of the earlier one**. In the depth-zero contended case, C finished its alpha part at 2.215 seconds and its gamma part at 3.136. The inspector finished the gamma inspection at 3.965 and started the alpha inspection at 5.192. These times come from the common simulator, using the part identifiers on the original manufacture and inspection results. [Case, journal hash and timestamps](11m-source-20261122.json)

The five-agent depth-two run on the shared-inbox binary chose a different schedule. For each of the three workers, inspection of its first original part had already started when its second original part finished. Matching the inspector's input artifact ID excludes the later reinspection of a replacement part. All 18 effects passed the same-run audit. This live run contributes zero instances to the 52 scripted observations above. [Per-worker artifact IDs and simulator times](11m-source-20261122.json)

With one finished-part inbox, 22 of the 30 scripted Wasm runs also inspected a later-read part before an earlier-read part. For example, the inspector read A's beta part at 3.49 seconds and A's alpha part at 5.19, then started their inspections at 12.57 and 5.33 respectively. In another run the inspector opened the inbox before manufacture started and received the completed part from B. On this executable all 30 runs passed replay, effect matching and the common score across 522 effects. [Run hashes and observed choices](11m-source-20261122.json)

Five live agents on that executable completed all six jobs, with two rework orders, in 215.20 seconds. The 18 effects matched their requests and replies, and the common simulator recorded zero violations. Each worker's first original part had entered inspection before that worker started its other job. The additional worker order above was exercised by the Wasm scripts. [Live depth-two trial](11m-source-20261122.json)

## What the common score can distinguish in 11H

At depth zero in environment v36, we sent the same 21 calls in three orders. One requested four parts, replenished once, requested the remaining four, then inspected and packaged them. Another packaged empty batches and inspected parts before manufacture. The third made all eight parts before replenishing. In each run all 21 calls succeeded and the simulator returned completion with zero violations. The original task requires available material at manufacture and an inspected part at packaging. This score alone cannot establish that an additional order satisfies those requirements. The original `do_job(job_id)` arguments also do not identify the workstation chosen for a flexibly routed job. [Original task](../benchmark/descriptions/11H/description.md) · [Tool arguments](../benchmark/descriptions/11H/tools.json)

The three runs used the common simulator directly with zero simulated delay. The calls, replies, scores and source hashes are in `output/verification/11h-domain-order-20261123/v36.json`, SHA-256 `d85183f0341dfa1078000c2ca7358130bc008bac8cb255afe2b1081439472a9a`. No agent or coordination method participated.

The upstream task starts with four units and each replenishment delivers one. We repeated the check with four replenishments so the good and bad sequences contain exactly the same 24 calls. In v36 all 24 first-worker permutations, packaging before production, and consuming eight units before restocking scored completion. In v37 all 24 permutations still complete. Early packaging now records four violations and all eight early inspections fail. Four attempts to make parts without stock return a recoverable refusal. Neither of those two sequences scores completion. The v36 and v37 records are `v36-matched.json` (SHA-256 `59c458913015fb50316c7ab4680d98d5ef649af502de7f792d9edaf4282a6125`) and `v37-matched.json` (`92e012dd5bea455bfc39b5212b8f7f3fd5bc2f7c08670bc65443e64e2b70a90a`) in the same evidence directory.

All methods may now include their actual workstation choice in a job request. With a single eligible station the world can identify it directly. An omitted choice for a flexible job is recorded as unknown. Each of the 24 orders also completed with all 16 combinations of the four flexible station choices (384 runs, zero violations). Overlapping calls on the same declared station or a fourth simultaneous tool use retain their resource violations. Passing the tool-only controls does not establish an 11H ChoreoFix or TraceFix execution. [World and route tests](../benchmark/tests/test_flexible_manufacturing.py)

In the pinned 11H TraceFix protocol each worker submits its first part and waits for the inspection reply before starting its second job. The inspector sends `pass` for every part, and the material handler supplies four units. The original task also describes failed inspections and rework. The protocol fixture is identical in the two upstream snapshots (SHA-256 `b12b720a801f9aad72d9a9555b0afaec88adee018babf7271777bae621b33d38`). [Worker A](https://github.com/Sensing-And-Reasoning/TraceFix/blob/36b4bd108fcd74f7efb17613aebbe3fdf55499a9/tracefix/pipeline/tests/fixtures/11H/Protocol_translated.tla#L55-L100) · [Inspector and material handler](https://github.com/Sensing-And-Reasoning/TraceFix/blob/36b4bd108fcd74f7efb17613aebbe3fdf55499a9/tracefix/pipeline/tests/fixtures/11H/Protocol_translated.tla#L232-L278)

We exercised an additional order directly against the common v37 simulator. Each worker made both parts before its first inspection. We varied the first worker (A–D) and injected zero, one or two inspection failures. Each rejected part was manufactured again with a new receipt and another unit of stock. Packaging named the replacements and their passing inspections. All 12 trials completed with zero violations. The journals are in `output/verification/11h-domain-order-20261123/v37-second-job-and-rework.json` (SHA-256 `dd9d4274dd44983569ee2b40b355f15802a2d29700a40b71e7acb09193a53d58`). Those 12 trials use the simulator directly. A separate seven-guest trial has since exercised the extra order on the projected ChoreoFix executable.

The 11H task requires a worker to request material and the material handler to respond (D2 and O2). The printed TraceFix handler releases four units and then waits for the inspector to finish. The common v37 event log records the handler’s physical deliveries but has no event for a worker’s request. Consequently, extra deliveries in that log cannot establish a legal extension. For this property, compare the observed worker request and its receipt by the handler to the subsequent physical delivery. Evidence of depletion and actual production is also needed to establish the full task. [11H task checklist](../benchmark/environments/11H/checklist.json) · [Common simulator](../benchmark/environments/11H/sim.py)

Two real wash guests exercised the worker-to-handler supply path with zero, two and five deliveries. With no outstanding worker request, a nonblocking replenishment returned a shell error and left the effect count unchanged, including after the last delivery. In both nonempty runs the handler corrected a malformed delivery, then read the delivery ledger twice and obtained the same physical receipts. For all seven deliveries the EPF receive commit at the handler preceded its outgoing order, and the stockroom receive commit preceded the simulator call. Each pair used distinct occurrences. The three captures replayed 183, 1,318 and 2,485 records. The common simulator recorded zero violations and incomplete production in all three. No model participated. The runs cover one worker and the handler; production, depletion, inspection, rework and packaging are outside this executable’s scope. These results do not establish a strict increase in legal 11H production schedules.

The per-delivery correspondence is in `output/verification/11h-material-supply-20261123/request-receipts.json` (SHA-256 `bffaaf1196da3cb7ca5f4c5b3e5e8124c7d03a0585de1ee51f327cc6d5c3d9e3`). The frozen executable SHA-256 is `c0cb6671dda7db9fbcfd4407703918df89e603313101360ff0a61a7f74690c41`. Its build receipt and per-case journals are under `owner-cases/` in the same evidence directory.

Four worker shells and one material handler subsequently ran the supply protocol on one executable. All four workers could request material before the handler served anyone. Requests in A, B, C, D order were served in D, C, B, A order. In another run the handler read all four requests before issuing its first delivery and served them in a different order. Each worker was served first in one of the four batches. An attempted delivery for another worker whose request the handler had yet to read left stock unchanged. So did a duplicate delivery. The seven scripted Wasm cases included zero deliveries and five repeated deliveries to C. All five guests exited in every case. EPF replayed 16,424 records, and each of the 23 actual deliveries matched a distinct worker demand and handler order. The common simulator recorded zero violations. These trials exercised material supply. The remaining 11H work includes manufacturing, inspections, rework and packaging. [Executable, case orders and evidence hashes](11h-material-orders.json)

Seven scripted wash guests subsequently drove all four physical batches to completion on one 11H executable. At depth zero all eight parts were made before the first inspection, in order D2, D1, C2, C1, B2, B1, A2, A1. The packager then chose A, C, B, D. That complete history includes an order excluded by the pinned TraceFix fixture described above. At depth two D2 and C2 failed inspection. Both were manufactured again, and each packaged item named its new part and passing inspection. In 11 conditions, 45 requests to pack missing or uninspected goods produced no physical packaging call. The two full runs reached the common simulator’s completion condition. All 11 passed EPF and the effect checks with zero score violations. These witnesses cover specific orders. Coverage of every TraceFix 11H execution and live-agent behavior remains open. [Per-case receipts, executable and journal hashes](11h-inspected-batches.json)

Each 11H worker can read its own current specimens and their actual inspection results from `/service/quality`. The physical receiver takes a snapshot at open. After a failed inspection, C and D could each identify the failed part in their own wash shell; after a replacement they could read the new part and its new result. On this executable, all eight parts were manufactured before the first inspection in the failure-free scripted trial, and all four batches contained the correct goods. The upstream fixture requires each worker to wait for inspection of its first part before making its second. This execution demonstrates an additional legal order. Preservation of every upstream 11H order has yet to be checked. [Worker readings, scores, source and journal hashes](11h-worker-quality.json)

A subsequent unscored trial gave all seven model participants the job IDs, eligible stations and batch contents from the common environment. Without this catalogue, a previous seven-agent trial had made four deliveries and no parts. With the catalogue, worker B finished its second part (receipt 9) before the inspector started measuring B’s first (receipt 10). All seven participants finished; the common world reported eight manufactured parts, eight passing inspections and four packaged batches, with zero violations. EPF checked 37,955 records. These data establish the additional order in an autonomous run. All 28 effects in that same journal matched their Endpoint requests, physical resource use, replies and common score. In a separate seven-agent trial at depth two, the first D1 and A1 parts failed inspection. The workers manufactured replacements, the inspector passed the new specimens and the packager received their exact part and inspection numbers. All four batches completed with zero violations. The auditor matched all 36 effects and EPF checked 108,036 records. [Receipt numbers and per-run evidence](11h-effect-receipts.json) [Frozen binaries, prompt hashes, times and receipts](11h-worker-quality.json)

## Reachable orders in 9E

The upstream paper fixture fixes each philosopher's fork acquisition order. Its next-state relation admits steps from any enabled philosopher. We extended it with one observation variable that appends the eater at an actual eat transition. It adds no guard to the upstream relation. With the three distinct constants in the fixture, TLC generated 276 states and exhausted 152 distinct states in the extended model. All six orders reached a terminal state with all philosophers done. The previous 9E global prescribed A, B, C. The [revised global](../src/tasks/philosophers/choreofs/global.rs) projects all six orders. A diner submits its validated meal arguments through an Endpoint after its own thought. A table participant receives a ready request and selects the corresponding global branch. The diner needs both fork Endpoints before its meal can execute. The guest's close completes when its close Endpoint is returned after the meal. The result does not establish first-come-first-served fairness, performance of an agent, or an expressiveness limit of MPST.

In six depth-zero runs, a scripted wash guest finished its meal before the next guest began thinking. Each run used the same executable and Wasm module, passed EPF with 1,468 observations, returned six fork Endpoints and scored six completed effects with zero violations. These are reachability witnesses. The waiter chooses a ready request, while the upstream fixture uses ordered acquisition at individual forks. Fairness under sustained demand and equality of every fork interleaving remain open. The six schedules use no model calls.

The paper source blob at revision `87b01a2` is `6198428d2500c58901aa6c52b4d50e155c544451`. We obtained identical terminal orders and counts with the local TLC (rev. `210df3a`, SHA-256 `0f56d6a813368c48008dfbecb23a73ab43a4a5e1bf09f026782a674aa9d4b3c9`) and the published TLC release asset (rev. `bc1b506`, SHA-256 `7e53aa636dac8a3cb0533f343115c0548e03fc0ce5edc7739becf58d3d0fb84f`). Neither JAR matches the historical comparison compiler pin. This is an independent reachability check of the original translated input. It does not qualify the comparison compiler.

To reproduce from the repository root after restoring the paper inputs, use a fresh directory. Set `TLA2TOOLS_JAR` to the absolute path of the TLC artifact being tested, or use the restored local copy. Put Java 17 or later on the search path. The upstream module declares its own name as `Protocol`. The final command prints each observed meal order in an all-done state.

```sh
root=$PWD
upstream="$root/vendor/tracefix-paper"
out=$(mktemp -d)
cp "$upstream/v3_agent_test/tests/fixtures/9E/Protocol_translated.tla" "$out/Protocol.tla"
cp analysis/dining_orders.tla analysis/dining_orders.cfg "$out/"
(
  cd "$out" || exit 1
  bash "$root/../hibana/.github/scripts/lib/resource_guard.sh" java -Xmx256m -XX:+UseParallelGC \
    -cp "${TLA2TOOLS_JAR:-$upstream/lib/tla2tools.jar}" tlc2.TLC -workers 1 \
    -dump states.txt -config dining_orders.cfg dining_orders.tla &&
  awk 'BEGIN {RS=""; FS="\n"} /"Done".*"Done".*"Done"/ {for(i=1;i<=NF;i++) if($i ~ /actions =/) print $i}' states.txt.dump | sort -u
)
```

On the same executable and v31 common world, three live Luna xhigh participants
chose their own wash commands. At depth zero the simulator observed meals in
B, A, C order and completed with zero violations. An offline audit of that
trial matched six fork requests and six returns to the effects and checked
1,578 EPF observations. The trial took 21.31 seconds and used 257,670 inclusive
tokens. The raw journal is in
`output/verification/9e-arrival-20261119.56SgM3/live-9e/` and its re-audit
is in the adjacent `live-audit.json`. This is one unscored run.

## Scoring and recorded orders

The current 9E global permits a diner to think again while the others eat.
Closing the thinking file sends the validated shell JSON to its effect owner.
The guest waits for that owner's acknowledgement after the simulator returns.
Malformed JSON leaves the same shell available for a corrected request. A meal still needs
both physical forks. To check preservation of the original visible actions,
we ran the same observer with `dining_actions.cfg`, recording thoughts in
lower case and meals in upper case. TLC exhausted 1,142 distinct states and
produced 90 distinct terminal action sequences. All 90 ran through real wash
guests and passed the effect and EPF audits on a single executable. A separate
run completed `abBacCaA`: A thought three times, B and C ate between its
thoughts, and A ate last. The upstream model visits each diner's think
instruction once. Thus the observed complete sets compare by strict inclusion
on this six-symbol alphabet. The comparison omits internal acquisition steps
and timing. It establishes no throughput or fairness advantage.

The 90 replays and the additional eight-action run used dining executable
`0290d15e8bda9049af3575103f5105fc42b4b6463a8d855b488381863acd8fa0`.
The eight-action run returned all six fork loans, recorded eight simulator
effects and passed EPF on 1,770 observations. Its wash commands were scripted.

On this executable we also ran three live Luna xhigh participants at depth
zero. Their instructions left the number of thoughts before a meal to each
participant and specified no seating priority. All three chose to think
once. A began eating before B started thinking, and the meals ran in A, C, B
order. The simulator scored completion with zero violations. The audit
matched all six effects and six fork returns and checked 1,574 EPF records.
The trial took 24.23 seconds and used 258,545 inclusive tokens. Under
`output/verification/9e-actions-20261119/`, `final/upstream-actions/` holds
the 90 original orders. The additional `abBacCaA` execution is in
`typed-attempt/evidence/three-diner-orders/reconsider/`; its audit identifies
the event journal by SHA-256
`6d89b5dbc45932f07cd8a2e3f545c5215e76c2b383c55d47915116ea50132d40`.
The live agents' prompts and journal are in `live-choice-9e/`, with the
offline verdict in `live-choice-audit.json`.

The November 19 five- and seven-diner globals allowed each participant to think again
from the same shell. In the adversarial Wasm runs every diner corrected a
rejected input, completed two thoughts and ate once. Five diners used ten
fork loans and seven used fourteen. All were returned. Disjoint meals reached
peak concurrency of two and three, respectively. Those binaries still prescribed
priority at contested forks. The November 20 revision below changed the arbitration.

Two unscored depth-zero trials used the same executable and common simulator.
The prompts left each diner the choice of how many times to think. All twelve
live participants chose once. In 9H, A had already begun eating when E and C
first thought. Each trial passed EPF replay and the effect audit.

| Task | Live participants | Meals in observed start order | Peak simultaneous meals | EPF observations | Inclusive tokens |
| --- | ---: | --- | ---: | ---: | ---: |
| 9M | 5 | A C D B E | 2 | 3,270 | 492,341 |
| 9H | 7 | A E F G C D B | 2 | 4,308 | 667,017 |

The journal hashes, fork returns and separate scripted and live action words
are in `output/verification/dining-reconsider-20261119/summary.json`. The
executable SHA-256 is `1feebeed2379a1fbf832a6552c52a704966e4c8060d2ee62ef11ec0601c39e41`.
On that same executable we reran all 90 upstream 9E action sequences and
the additional sequence `abBacCaA`. Every run completed with zero violations,
returned six forks and passed EPF and the effect audit.

For the 90-trace replay, copy `analysis/dining_actions.cfg` into the TLC
directory above and rerun TLC with `-dump source-states.txt -config
dining_actions.cfg dining_orders.tla`. Set `CHOREOFIX_DINING_TLC` to that
directory, `CHOREOFIX_EVIDENCE_ROOT` to a fresh output directory and
`CHOREOFIX_PHILOSOPHERS_WASI_BINARY` to the selected executable. From the
repository root run the following command through the same resource guard:

```sh
cargo +stable test --locked --manifest-path tools/runner/Cargo.toml \
  dining_source_trials::upstream_visible_actions -- --ignored --nocapture
```

The common dining scorer through environment v30 accepted a meal followed by
the same diner's first thought. Environment v31 observes the completion time of
each diner's actual thought before a meal starts. An early meal still executes
in the simulator and remains a violation after a successful retry. A pending
operation earns no completion credit. The 9E scorer test drives all 720 orders
of the three thoughts and three meals through the tool registry. Exactly 90
complete without a violation, covering all six meal orders. Separate 9M and 9H
tests distinguish overlapping meals that share a fork from disjoint meals.
These tests exercise the common world's scoring. The application needs
separate evidence through its guest shells and fork Endpoints.

These are the depth-0 historical live-agent runs selected in the [paper inventory](README.md). We checked each source journal against its recorded SHA-256. A dispatch is a shell command writing to the corresponding service file. An effect start is the simulator's `domain_start` for that tool.

| Task and operation | Dispatch order | Effect start order | Global used by that run |
| --- | --- | --- | --- |
| 9E meal | A C B | A B C | A, then B, then C |
| 9M meal | A B C D E | A C D B E | A and C can overlap, as can B and D. The global assigns priority at shared forks. |
| 1E commit | B A C | A B C | Commits in A, B, C order. Preparation runs concurrently, and testing can overlap the next commit. |

For example, 1E dispatched B's write at 18.766 s and A's at 19.255 s. The simulator started A's commit at 19.296 s and B's at 20.003 s. These timestamps establish the two orders. Dispatch alone cannot establish when every prerequisite was ready. The 9M and 1E task descriptions require exclusive use of shared resources and do not prescribe those priorities. This check enumerated only the upstream 9E fixture. The three selected runs do not estimate a latency or completion-rate effect.

## Fixed priorities in previously qualified ports

The November 19 inventory recorded 36 distinct live-qualified tasks in 43 conditions. A completed run witnesses its own order. The following source inspection compares the programs used for those results with the original task descriptions.

| Task | Upstream constraint | Extra order in the November 19 executable |
| --- | --- | --- |
| 1M, 1H | Developers with overlapping module sets take turns committing. | The [codebase global](../src/tasks/codebase/choreofs/global.rs) groups developers into predetermined waves. B cannot take the database first while A is still designing. |
| 2E, 2M, 2H | Writers with overlapping sections take turns editing them after preparing their own drafts. | The [writing global](../src/tasks/writing/choreofs/global.rs) chooses A before B on their common section. The five- and seven-writer variants retain fixed waves. |
| 9M, 9H | Neighbors need both adjacent forks, and disjoint pairs can be used simultaneously. | The old executable fixed the first user of each contested fork. The [November 20 global](../src/tasks/philosophers/choreofs/global.rs) admits either neighbor first. |

The November 19 3E report port also specified an author priority. Its global placed A's first section write before B's, and A's reference update before B's. The global in the selected depth-2 live record had the same SHA-256 as that version. The [task description](../benchmark/descriptions/3E/description.md) requires exclusive access to each shared resource and review of each author's material. It gives neither author precedence. In the common environment we let the first researcher finish all three preparation steps while the other remained idle. Both authors went first, each with writing before or after their reference update, crossed with both review orders. All eight runs completed, with 72 effects and zero violations. These runs used the simulator's ordinary tools, with no Wasm guest or model. The previously qualified 3E executable has no B-first writing witness. [Calls, results and source hashes](../output/verification/3e-author-order-20261120/common-world-orders.json)

The same 3E version also made the first section review wait for both authors' sections and references. Its review validation required a two-section snapshot even though the actual review identifies one section. In two further common-world trials the editor approved the first author's section before the other author began research. A and B each went first. Both reports completed with zero violations, and each approval referred only to the material it reviewed. [Requests and review receipts](../output/verification/3e-author-order-20261120/early-review-orders.json)

The 3E rewrite gives the first editor request to the author whose material it names. The initial document owner passes the actual section and reference artifacts and the editable Endpoint to the subsequent document owner. Both recheck the first receipt against its section. In two real three-guest Wasm runs the editor returned a review to the shell before the second author started research, once in each direction. Each run completed nine effects, including both reviews and final assembly, with zero simulator violations and zero model calls. Four more runs on the same binary covered either author going first and either writing or updating references first. All six completed 54 effects with zero simulator violations. All six complete journals subsequently passed EPF replay and the offline request-to-effect audit. The early-review witness needed 1,379 derivation steps. The old initial workspace held 1,047 and the search ran for 309 seconds before it was stopped. The runner now also reserves room for the compiled source events before it enumerates smaller witnesses. The proof limit and final checker are unchanged. [Six same-run audits](../output/verification/3e-author-order-20261120/same-run-audits/summary.json). [Early-review scores and exact journals](../output/verification/3e-author-order-20261120/reviewed-material-score-summary.json)

The earlier 4M global joined all four edits before validation. The common world accepted either module publishing before the other developer began. We tested both first developers, both edit orders and both validation orders. All eight trials completed twelve effects each with zero violations. The second developer's shared-library refactor produces the same bytes, so the first module's receipts stay current. [Common-world schedules](../output/verification/4m-independent-validation-20261120/common-world-orders.json)

In the [revised global](../src/tasks/shared_refactor/global.rs) each module reads its own candidate from the sole repository after its developer's two edits. A reviewer and a tester can work independently. Publication rechecks the current physical code against both results. Five real Wasm guests completed the eight module-at-a-time schedules and the eight interleaved schedules on one binary. All sixteen passed the EPF, effect and common-score audits (192 effects, 48,592 observations, zero violations). The production receiver on the same global rejected twelve forged validation inputs. Five live Luna participants completed a separate trial on that binary in 41.22 seconds with twelve effects and zero violations. The gate exercises those sixteen orders. The port still specifies one validation of each kind for each module. [Source-bound results](../output/verification/4m-independent-validation-20261120/verified-results.json)

Two joins in the previously qualified programs restricted integration. The earlier 6M global placed integration after both initial preparations. The [original workflow](../benchmark/descriptions/6M/description.md) allows an approved developer to merge and requires any failed CI to be repaired before the next merge. The common simulator completed a ten-effect trial in which B prepared, merged and passed CI before A started. In [6H](../src/tasks/staged_integration/global.rs), release B followed the join of preparations B and C. The [task](../benchmark/descriptions/6H/description.md) explicitly requires deployment in A, B, C order. The common simulator completed a 21-effect trial in that order in which C first started work after B had already deployed and validated. Both trials used the ordinary tool registry with zero delay and no injected failures. Both scored complete with zero violations. The requests, results, event records and source hashes are in `output/verification/6mh-preparation-order-20261120/common-world-orders.json`. The revised 6H global permits each developer to start implementing after the preceding feature has already passed staging. The seven-guest Wasm test completed all 21 effects on that schedule, including B’s merge before C started implementing. The pre-change executable rejected the same B merge. The separate question of a later feature merging before the preceding stage has passed remains open: the upstream workflow fixes deployment order, while the port also fixes merge order. The 6M schedule still needs actual Wasm evidence. Its resolver also chooses the earlier approval even if both features are eligible and the later-approved developer wants to merge first. The common simulator accepted both merge orders after each approval order (four runs, ten effects each, zero violations). See `output/verification/6mh-preparation-order-20261120/6m-approval-and-merge-orders.json`.

In 6M, two real five-guest Wasm trials finished both implementations, wrote both test suites and approved both candidates. Each time the later-approved developer alone opened `/service/merge_ready`. Both reads remained pending until the 45-second guest deadline, with six completed effects and no merge. The opposite orders blocked the opposite developers. On that same executable an approval-aligned control completed ten effects and passed the audit. The common simulator accepts both crossed orders. The ordinary family gate now assigns review, test-writing and first-merge order independently (eight initial cases and three repair cases). The global used in those trials gave the earlier approval merge priority. One trial rewrite denied the other developer's independent CI-result read; a parallel rewrite made the original and retry submissions ambiguous during projection. Neither replaced the application. See [the journals and build hashes](../output/verification/6m-merge-submissions-20261120/verified-results.json).

On November 20 a candidate 6M global admitted the first actual merge request from either approved developer. The five Wasm guests completed all eight combinations of review, test preparation and first merge, with 80 effects, 48,704 EPF records and zero violations. On **that same executable**, a failed CI followed by a rejected repair review left a developer waiting on `/service/merge_ready` after 14 effects. A different layout passed two recovery cases with 21 and 32 effects. Its third recovery case stalled on `/service/peer_review` after 17 effects. Removing the separate readiness file exposed an earlier wait on a premature merge. We retained the runnable port and the full qualification matrix. Its rebuilt binary matched the pre-experiment hash. Repeating the third repair case on that binary completed 26 effects, with 15,117 EPF records, 488 rejected record mutations and zero simulator violations. These candidates used no model calls. [Run records and executable hashes](../output/verification/6m-merge-arbitration-20261120/verified-results.json)

A further 6M candidate moved each readiness read onto the developer's review file. With both features approved, the other developer's valid integration read was denied after six effects. The repair trial also stopped before any effect completed. The candidate was discarded. Rebuilding the previous source reproduced its exact executable hash. [Failed trials and restored binary](../output/verification/6m-independent-merge-20261120/verified-results.json)

The revised 6M repository accepts either approved developer's actual merge request. The global delivers each interface change before it splits the review and test work. It sends the peer's review feedback on the same sequential path before the other review replies. After a failed CI, a developer can try an obsolete peer read, get a shell error, and continue the repair. The five Wasm guests exercised all eight combinations of initial review, test-writing and merge order, including B merging while the earlier-approved A withheld its request, and the converse. All three review-rejection and CI-repair cases passed on that same binary. EPF checked 93,184 producer records across the eleven trials, the effect audit matched 159 simulator calls, and each trial scored complete with zero violations. One run ran out of disk space while saving setup for a recovery case. The retained and resumed cases have matching source, executable, harness and projection hashes. Five live agents then completed depth 2 on the same binary in 477.89 seconds, with 26 effects and zero violations. Integration still follows both initial preparations. [Cases, journals and audit hashes](../output/verification/6m-peer-feedback-20261120/verified-results.json)

A trial that started the first integration alongside the other preparation failed projection. Its alternatives had different first visible controllers. The approved developer's ability to merge before the other preparation is still open on the runnable global. [Compiler diagnostic](../output/verification/6m-peer-feedback-20261120/early-integration-build.log)

Two additional five-guest 6M regressions submit the approved merge while the other developer stays idle. A and B each finished implementation, test writing and approval, and read their merge readiness. In both directions the merge file operation waited until the 45-second test deadline and the simulator recorded no merge. These cases are in the ordinary family inventory. The auditor now checks the test receipt actually delivered before each publication and requires current test material for every published feature. That version joined both first submissions. [A-first and B-first runtime journals](../output/verification/6m-peer-feedback-20261120/early-ci-volume/)

The revised [6M global](../src/tasks/feature_delivery/global.rs) lets each approved developer submit its merge independently. The repository owner receives the actual request on the delegated merge endpoint. It admits the next publication after CI on the previous one, and a failed CI admits the repaired feature. Each review owner delivers its feature's actual CI result to the existing integration files. The repository finishes with the two returned review endpoints.

All ten initial-order conditions and three recovery conditions passed on one executable. In two conditions one developer completed its merge and CI while the other had not started implementation. Across the 13 five-guest Wasm runs, EPF and the effect auditor checked 179 simulator calls. Recovery runs rejected 1,554 record mutations. The common simulator scored all 13 complete with zero violations. These scripted runs made zero model calls. [Initial orders](../output/verification/6m-peer-feedback-20261120/ready-feature-first/initial-orders.log) · [Recovery conditions](../output/verification/6m-peer-feedback-20261120/ready-feature-first/repair-orders.log)

The 6H common-world check then tried all six permutations of the three merges. Each merge was followed by CI. All six runs deployed and validated A, B and C in that order after the last merge, and each scored complete with zero violations. The extra merge order remains a confirmed difference. The revised port passed the paced and concurrent 21-effect Wasm trials and its 53-effect recovery trial. Seven live agents passed the separate depth-2 recovery pilot, its EPF audit and the same-run effect and score checks. The pilot used the current ordered merges. Its complete record, exact executable and the six common-world schedules are under `output/verification/6h-late-preparation-20261120/`.

The 6H repository retains each publication and its CI receipt. The staging data checks distinguish the feature publication from the later main revision on which CI ran. All six simulator merge orders passed the Rust checks for 18 deployments and their validations. The 27 native tests include rejection of mismatched inputs and invalid rollbacks. [Rust receiver checks](../output/verification/6h-late-preparation-20261120/integrated-material-orders.log)

In the subsequent 6H revision the repository takes an eligible publication request from any developer. Staging receives the requested feature's publication and the current tested repository head before deployment. The staging Endpoint passes from A to B to C after successful validation. Seven real wash guests merged C, B, A and then deployed and validated A, B, C. Concurrent and paced trials also passed on that executable. Each run completed 21 effects with zero simulator violations and passed its own EPF and effect audits. The depth-2 run completed all 53 effects, including two rollbacks, and passed both audits and the common score. The additional premature-release assertion still failed. For four of the five nonblocking reads the shell reported permission denied. For the fifth it reported temporarily unavailable. All five returned control without delivering a release. The test retains the required error on every read and saves the completed effect audit before reporting that discrepancy. These four runs used no model calls. [Run evidence](../output/verification/6h-late-preparation-20261120/independent-publication/)


On the frozen executable the seven-guest Wasm gate passed the ordinary 21-effect run, including the check that B cannot deploy before A validates. In a separate run all three features passed review, then C alone submitted the first merge. Wash rejected the close of C's merge file with permission denied. The reverse-order regression requires ordinary C, B, A merges followed by A, B, C staging and remains failing. [Ordinary Wasm result](../output/verification/6h-late-preparation-20261120/checked-staging-inputs/6h-correct-order-guard.log) and [reverse-order Wasm result](../output/verification/6h-late-preparation-20261120/checked-staging-inputs/6h-reverse-first.log).

The table describes the binaries from the November 19 inventory. We subsequently qualified revised 1M, 2E, 2M, 2H, 9M and 9H programs. The November 19 seven-developer 1H program fixed the initial commit waves and the test continuations. The remaining inventory has not been exhaustively compared with upstream schedules.

A paced real-Wasm trial reproduced the extra 1H order. Only B was allowed to issue commands. B completed design and implementation while the six other developers stayed idle. Both of B's modules were free, yet no commit effect occurred before the 180-second deadline. The journal and test result are under `output/verification/1h-module-arrival-20261120/b-first-before` and `b-first-before.log`. The codebase boundary suite now specifies each of the seven first developers, a complete reverse order, and a failed first test that B must repair before anyone else starts. The common simulator and tool registry accepted the B-first repair order with the first test of each developer forced to fail. Each developer repaired and passed before the next started designing, for 49 effects and zero violations. See `common-world-b-repairs-first.json` in the same directory. That timeout used the previous wave-based executable.

Three trial globals exposed different constraints while removing the waves. The first put different developers' test replies into one shared module's repeating branch, which imposed an unsupported receive order. Moving shell exits out of that branch still imposed an order on revised submissions from different files. When each module received its own requests directly, the initial and repeated operations overlapped on the same public Endpoint selector in parallel branches. The compiler refused all three. The frozen input and diagnostic are in `design-test-replies`, `design-file-exits`, and `design-direct-owners` beside the trial.

Two further 1H candidates compiled. In one, B received its first grant and the next parallel Endpoint operation failed with a phase invariant error. In the other, processing B's request from the file succeeded, but the module's outgoing grant was unavailable while the other developer was idle. Both stopped after design and implementation, before any commit effect. These two candidates were discarded. [First Wasm trial](../output/verification/1h-module-arrival-20261120/arrival-wasm.log) and [second Wasm trial](../output/verification/1h-module-arrival-20261120/ordered-commit-wasm.log).

The current 1H global gives each module owner the typed requests from its contenders. The developer holds its file and two module fragments across its whole participation, including test and repair. The order of acquiring modules prevents circular acquisition. A developer does not wait for an idle developer to be chosen. A real seven-guest trial let B finish its initial commit, fail its test, repair, recommit and pass before C started. It then completed C, D, E, F, G, A. The journal passed EPF and effect auditing, and the neutral simulator scored complete with zero violations. [Same-run journal, audit, simulator score and record mutations](../output/verification/1h-module-arrival-20261120/module-scope-wasm/codebase-direct-1795137643230772000/1H-b-repairs-first/)

On that same binary, seven paced trials placed A through G first in turn. Each first developer finished testing before the next started designing. All seven completed 196 effects with zero violations and passed the EPF and effect audits. Separate trials covered the reverse order, three simultaneous commits on disjoint modules at the original delays, and recovery after repeated test failures. Including the B-first repair, these eleven scripted runs completed 413 effects. They used zero model calls. [Seven first developers and journal hashes](../output/verification/1h-module-arrival-20261120/seven-first-commits.json).

In the previous 1M program, B had completed design and implementation. Both modules were free, and the four other developers remained idle. B could not commit during the 180-second test. In the revised program each module owner receives a typed request from either contender. The owner requests the second module only when the first is available. This preserves an acquisition order between resources while letting any developer go first. Eagerly reserving both had serialized five simultaneous requests in the original-delay test.

All eleven revised 1M Wasm conditions share one executable. Six trials let each developer go first, including a complete reverse order. The normal-delay concurrency trial observed two overlapping commits. All eleven journals passed EPF and the effect audit, and the common simulator scored ten complete. The external-test-failure fixture produced its intended negative business result. Five live agents subsequently committed in the order C, D, B, E, A in 31.21 seconds. Two independent commits overlapped. The audit checked twenty effects and ten resource returns with zero violations. These observations establish alternative orders and overlap for the tested inputs. The source, journals and hashes are under `output/verification/1m-module-arrival-20261120/`.

In the revised 2E [global](../src/tasks/writing/choreofs/global.rs), each writer submits its own prepared draft. The editor can receive any of the three submissions and lends the corresponding pair of section Endpoints. Every pair of writers shares a section. Six [real Wasm trials](../tools/runner/src/writing_boundary.rs) ran ABC, ACB, BAC, BCA, CAB and CBA. In each trial one writer finished its review before the next writer started reading. Each journal contained twelve effects, six returned section Endpoints and 10,776 EPF observations. The common score recorded completion and zero violations. These six scripted trials do not measure how simultaneous submissions are scheduled. The frozen source and journals are under `output/verification/2e-writer-order-20261120/`.

The revised five- and seven-writer programs arbitrate each section independently using the submitted draft. Six five-writer schedules and eight seven-writer schedules placed each writer first and included a complete reverse order. Each writer finished the review of its actual edit before the next began reading. The same executable also passed all fifteen standard writing trials across 2E, 2M and 2H. In each family the injected terminal review failure produced a negative business score. With all drafts ready, two five-writer edits and three seven-writer edits overlapped on disjoint sections. Five live agents started writing in C, D, E, A, B order in 26.55 seconds, with a peak of one write. Seven started in A, B, E, G, D, C, F order in 28.23 seconds, with a peak of two. Both live records passed EPF, effect matching and common-world scoring with zero violations. The frozen build, order trials and live audits are under `output/verification/2mh-section-arrival-20261120/`.

In the original five- and seven-seat [dining trials](../tools/runner/src/philosophers_boundary.rs), A finished thinking and eating and B finished thinking. B then submitted its meal while C and the other diners were idle. Both forks were free. In both trials the simulator saw no B meal before the 60-second test deadline. The scripts used zero model calls. The recorded simulator effect order was A think, A eat, B think. The two journals and the candidate projection diagnostics are under `output/verification/9mh-arbitration-20261120/`.

The revised five- and seven-seat globals receive actual meal submissions. The first submission determines which diner has first use of both adjacent forks. Each remaining fork can serve either neighbor first. A diner must hold both physical fork Endpoints to eat. On the same executable each of the five or seven diners ate first while the others were idle. Six five-seat schedules and eight seven-seat schedules completed, including reverse order. All fourteen real Wasm journals passed EPF, effect matching and the common simulator score. These paced trials exercise the named first seats and both relative orders of every adjacent pair. They do not measure the scheduler's choice between simultaneous arrivals.

On the same dining executable, five live Luna agents started their meals in B, A, C, E, D order (26.68 seconds). Seven started in E, D, B, G, C, A, F order (33.33 seconds). At peak, two and three diners respectively ate at the same time with disjoint forks. The two journals passed EPF and independently matched all 10 and 14 business effects and fork returns. The common simulator completed both trials with zero violations. The three-, five- and seven-seat normal and adversarial Wasm regressions also passed all six cases, including 120 rejected record mutations. The per-run journals, hashes, build receipt and audits are indexed by `output/verification/9mh-arbitration-20261120/verified-dining-results.json`.

We also held the first diner fixed. After A ate, the five-seat guests completed both B, C, D, E and E, D, C, B. With seven seats, the guests completed both B through G and G through B after A. Each next diner started thinking only after its predecessor finished eating. This tests whether a first grant to A imposes a direction around the rest of the table. The ordinary qualification now includes both orders. On the same dining executable all sixteen five- and seven-seat schedules passed the same-run EPF, effect and score checks. The journals contain 196 effects, 196 fork returns and 46,892 EPF records. The schedules used no model calls. See `output/verification/dining-after-first-20261120/verified-orders.json`.

The current gate fixes **each** diner in turn as the first, then tries both directions around the remaining seats. On the same dining executable, all ten five-seat and fourteen seven-seat trials passed. For each physical fork we ordered the two actual Endpoint receipts by their positions in that trial's journal. For every choice of first diner, both neighbors obtained each fork outside that diner's pair first in separate trials. All 296 fork Endpoints were returned. The 296 effects matched the 24 trials' journals and common scores, with 70,816 EPF records and zero violations. These runs used scripted wash commands and paced arrivals. Simultaneous-arrival fairness remains unmeasured. [Grant order by fork and first diner, with journal hashes](../output/verification/dining-seat-orders-20261120/verified-orders.json)

Three live model participants chose A, B, C on the same revised 2E binary. All three finished in 28.14 seconds. The offline audit matched twelve effects and six section returns, with 2,823 EPF observations and no simulator violations. The fifteen existing writing trials also passed. In the three trials with an injected terminal review failure the simulator recorded an incomplete task. The run records and hashes are under `output/verification/2e-writer-order-20261120/{live,family}/`.

## Ready developers in 1E

Each pair of developers shares one of the three modules. All pairs of commits therefore conflict, but the task gives no developer priority. In the revised [global](../src/tasks/codebase/choreofs/global.rs), each developer can submit as soon as its own implementation is ready. The repository receives an actual typed request, forwards its arguments to the submitting developer and lends that developer the two module Endpoints. It can grant the next pair when the previous loans return. A developer can run its local tests while the repository serves another developer.

Six scripted trials delayed the other two developers until the first had finished testing, then delayed the third until the second had finished. The common simulator observed all six complete orders. Every trial recorded twelve business effects, returned six module Endpoints and passed EPF with 3,879 observations. Another five mechanism trials exercised malformed or early shell requests, externally injected test failure and the original operation delays. The injected failure produced an unsuccessful business score through a normal protocol exit. All eleven records passed the offline audit. These trials establish each developer can go first while the others are idle. They do not establish FIFO fairness for simultaneous requests.

Three live Luna xhigh participants used the same binary without a prescribed commit order. The simulator observed commits by C, B and A, in that order, and scored completion with zero violations. The audit matched twelve effects, six returned module Endpoints and 4,957 EPF observations. The trial took 35.05 seconds and used 527,383 inclusive tokens. The scripted records and frozen source are under `output/verification/1e-arrival-20261119/{orders,build}/`, and the live record and its offline audit are under `{live,live-audit.json}` in the same directory. The source task permits all six winners' orders. The strict extension over upstream visible traces is the separate 9E result above.

## Choosing a migration order in 4H

Seven scripted wash guests completed the full migration on one executable in 48 conditions. We crossed all six schema migration orders with all six service test orders, then ran six test-repair cases and six deployment-repair cases. Each run registered three services. EPF checked 376,962 observations, the auditor matched 972 effects to requests and replies, and the common simulator returned a complete score with zero violations in every run. [Case results, hashes and receipts](4h-service-registration.json)

When B's deployment failed, DevOps could register both C and A before rolling back B. In another run it rolled B back immediately. For A and C we likewise observed both immediate rollback and an independent registration before rollback. In all six cases the failed service subsequently got a new build, review, test and deployment before registration. The source requires each service's own schema and successful staging result at its registry receiver. Clients can submit another service's migration before reading the first reply. The exclusive staging Endpoint still serializes the physical operations. These cases establish choices available in the shell without measuring how often an agent chooses them.

In the first seven-agent live trials at depths two and zero, the reviewer exited after approving the three services. At depth two, A had already built a replacement after a failed test and was waiting for another review. At depth zero, A had deployed and B and C still had outstanding work. Both runs ended with `EndpointDropped`. Their common scores were incomplete after 13 and 11 effects respectively, with zero violations. EPF accepted the captured prefixes of 8,439 and 6,556 observations. We kept both runs. For subsequent pilots we clarified what the existing deployment-result file communicates about the end of each service's review and test work. [Frozen trial hashes and outcomes](4h-service-registration.json)

On the executable that reports both test outcomes to DevOps, the reviewer read A's repaired candidate while B and C had no new candidate. Nonblocking reads of their two files returned immediately. From the same wash shell the reviewer approved A. The tester then passed A before testing B or C. EPF accepted 8,635 observations, the audit matched all 22 effects, and all three services registered without a violation. This scripted run exercises the choice that a reviewer missed in the earlier depth-two live trial. In a separate depth-zero trial on the same executable, seven live agents completed a migration following the service dependencies their architect supplied. [Trial records](4h-live-registration.json)

The original task assigns one staging environment to the deployment pipeline. Its resource map puts schema migrations on that environment. A single resource imposes mutual exclusion. It does not select which service goes first. The revised [4H protocol](../src/tasks/microservice_migration/preparation.rs) lends the staging Endpoint after design. DevOps chooses a service by writing to its ChoreoFS file; each successful request and reply uses the borrowed staging Endpoint. Testing on the separate test environment can proceed throughout this loan.

We tested all six orders of the three schema migrations using seven real wash guests per run. The tester independently used C, A, B in every run. Each guest could correct an early or mistargeted request in the same shell. The test also submitted the next service's valid arguments before reading the first service's reply. The shell reported an error, and DevOps subsequently performed that migration successfully. Each run produced exactly three migration effects. EPF recorded the staging loan, the request and reply for each migration, and the returned Endpoint. The auditor matched each request and reply to the original simulator call and result.

Those earlier depth-zero runs ended after preparation. The original task permits all six migration orders. The 9E comparison above additionally checks a visible sequence outside the published TraceFix model.

The [nine seven-guest recovery runs](../output/verification/4h-test-recovery-20261119/summary.json) also show when testing could start. In each run the common simulator recorded C's test after C's review completed, during B's review and before A's review started. We matched C's candidate and review receipt across the two calls before comparing their start and completion times. In two of the three injected-failure runs, the developer started rebuilding the failed service while another service still had a test outstanding. The third injection hit the last test. These scripts chose C to test first in every run. The nine results establish an executable path through this prefix; none completed deployment and registration. The summary and its individual result hashes are identified by SHA-256 `d14de3700374a0818f45a3c496cfad8ddeaf7369f532e00dfd9fc5f8a651a0a9`.

We next varied test order independently of migration order on one executable. All 36 pairs of orders completed the preparation protocol. Each service tested first in twelve of those runs. Three further runs injected a test failure at the first, second or third test. Across the 39 runs the simulator recorded 510 effects and zero violations, and EPF checked 192,696 observations. In 27 runs at least one test began before a different service's review started. In 15 it began during another service's review. Every test cited its own candidate and a review that had already completed. The reviewer's shell received all 114 positive test results and the three fresh candidates rebuilt after a failed test. Those runs ended before a second review of the repaired candidates. The guests ran scripted commands. Deployment and registration were outside this executable's scope, so all 39 task scores were incomplete. [Per-run orders, counts, revision receipts, and journal hashes](4h-preparation-orders.json)

On a later executable the original reviewer also performed the new review. We failed each of the three test positions in turn. For each position we tried immediate approval of the repair and two consecutive requests for changes before approval. Across six seven-guest runs this produced twelve new reviews, each tied to a distinct revision within its run. The reviewer received the service Endpoint back from the developer. We matched the request, the simulator's decision and both shell replies to that revision. EPF checked 35,130 records. The common simulator recorded 102 effects and zero violations. All six runs ended before retesting or deployment and scored incomplete. [Review receipts and journal hashes](4h-repair-reviews.json)

### Deployment and registration in the common simulator

Can DevOps register A while B and C still await deployment? We tested the common simulator with three services whose reviews, tests and schema migrations had succeeded. For each of the 25 acyclic dependency graphs an architect can declare on these services, we tried all 90 orders of the six remaining actions in which each deployment precedes its own registration. We injected no failures. Across the 2,250 graph/order pairs, 720 completed with zero violations. The other 1,530 recorded violations. The zero-violation cases were exactly those where every declared dependency had already deployed when its dependent service deployed.

| Dependency graphs | Legal orders per graph | Graph/order pairs with zero violations |
| ---: | ---: | ---: |
| 1 | 90 | 90 |
| 6 | 45 | 270 |
| 6 | 30 | 180 |
| 12 | 15 | 180 |

A barrier requiring all deployments to finish before any registration would lose 432 of the 720 legal pairs. This count follows from the ordering constraints. Each fixed deployment order admits 15 interleavings with the registrations. Only six put all three registrations last. For example, with no declared dependencies, deploying and registering A before deploying B is a valid completion prefix. In a graph where B depends on A, B may deploy once A has deployed, even if A has yet to register.

These measurements exercise the scoring environment. The seven-guest Wasm experiments above cover preparation and schema migration. The [per-graph measurements and simulator input hashes](4h-deployment-orders.json) identify the exact evaluation inputs. The summary's SHA-256 is `bdec659bc61b38a1907a6e864d448f61c21ff9f166ae02618c991b1625b0af9f`.

A failed deployment also leaves an independent service free to enter production.
We assigned the three services the roles of failed service, independent service
and service that depends on the failed one in all six ways. Each started with a
reviewed and tested candidate and a completed schema migration. We failed the
first deployment and tried all 28 placements of the independent service's stage
and registration among the failed service's rollback, rebuild, review, test,
restaging and registration. All 168 schedules completed with zero simulator
violations. In six of them the independent service registered before the rollback.
The dependent service subsequently staged against the recovered deployment's
receipt in every run. A global that pauses all cutovers on any deployment
failure would remove those six legal executions. These trials used the common
simulator directly and made zero model calls.
[Recovery schedules and receipt checks](../benchmark/tests/test_microservice_migration.py)

In the subsequent 48 completed seven-guest Wasm runs we measured when the common simulator actually used each resource. The original 4H tool-to-resource map assigns schema migration, deployment and rollback to `STAGING_ENV`, and tests to `TEST_ENV`. Among 300 staging uses and 156 test uses, no two uses of the same resource overlapped. In 22 of the 48 runs, a migration and a test occupied their respective resources at the same time. For example, in `abc-tests-acb`, receipts 11 and 12 overlapped for 18 ms. We counted a pair only when both effects had started and neither had finished. This measures concurrency in the simulator under scripted shell inputs. [Original resource map](../benchmark/descriptions/4H/metadata.json) · [Per-run hashes and measured intervals](4h-service-registration.json)

To reproduce the seven-guest preparation test from the repository root, build the `microservice_migration` family with the runner's `--build-wasi` option. Set `CHOREOFIX_MICROSERVICE_MIGRATION_WASI_BINARY` to the built executable and `CHOREOFIX_EVIDENCE_ROOT` to a fresh directory. Run the following under the repository's resource guard.

```sh
cargo +stable test --locked --manifest-path tools/runner/Cargo.toml \
  microservice_migration_boundary:: -- --ignored --nocapture
```

## Choosing a rebuild in 10M

Two scripted, five-guest Wasm runs began with the same A, B, C build order. Each used the same executable, shell module, depth, delay, invalid-input probes and injection settings. The first test of A found unavailable inputs. The first tests of B and C failed by injection. All three modules were therefore eligible for reconsideration. The integrator chose a module by writing its name to the projected `/service/rebuild` file. The next fresh assessment also failed by injection.

The other five injection cases varied the initial build order as well. The table lists the actual order of simulator effects. Every trial reached the final link with zero violations.

| Initial builds | Guest preference among eligible modules | Actual rebuilds | Matched effects | EPF records |
| --- | --- | --- | ---: | ---: |
| ABC | ABC | AABC | 15 | 48,589 |
| ABC | CBA | CCBA | 15 | 46,070 |
| ACB | CAB | CCAB | 15 | 47,049 |
| BAC | BCA | BBCA | 15 | 46,884 |
| BCA | BAC | BBAC | 15 | 48,633 |
| CAB | ACB | AACB | 15 | 46,246 |
| CBA | ABC | AABC | 15 | 46,576 |

Every module was rebuilt first in at least one trial. The first two rows also isolate the effect of changing the guest's preference with the initial order held fixed. In both, the effect auditor rejected a coherent substitution of another module name in the recorded shell choice. This checks whether the auditor can distinguish the choice from the module actually rebuilt. All seven trials used scripted guests and zero model calls.

The runtime SHA-256 was `a6a95a2f92881be1a91dcc9a623f96a66783fedee928a66df66e01f6c50fdc3d`. The journals have SHA-256 `106d0ad5ed6be29a3c21b043ba8f685027dc88ed2dd6a9cac0a2cad065f4930d` and `6d19548df1247ad3c67d2f2e309209a5ca44256ea58b9a3392d27a28b638e5aa`. The [Wasm regression](../tools/runner/src/cascading_build_boundary.rs) includes these two conditions in the `cascading_build_boundary::` qualification.

Across all 27 scripted conditions on that executable, the common simulator finished and the EPF and effect audits passed. A separate depth-2 pilot used the same executable with five Luna xhigh participants. At 164.51 seconds the integrator selected module B for a rebuild. After that selection, builder B tried the update, compile and outcome files and did not read its reconsideration file. At 308.68 seconds it issued `exit 0` before a final link. Hibana reported `EndpointDropped`. The simulator recorded eight effects and an incomplete task with zero violations. This live pilot failed. Its journal SHA-256 is `455b05f96c448df8045db7df6e33d3474da5e6eb5fab2ac6e21a5225bca7d334`.

## Which build orders count in 10H?

The upstream task leaves the four builders free to compete for two slots. Its checklist also specifies an order within each module. For module A, validation of A precedes the functional test that qualifies A for integration. This allows that test to run while the validator checks a different module. [10H task](../benchmark/descriptions/10H/description.md) · [Checklist item O1](../benchmark/environments/10H/checklist.json)

In common environment v35, all 24 initial builder orders received a complete score even when the functional tests preceded the validations. The two receipts referred to the same current object, but the audit did not establish the order required by O1. In v36 an early test can still return its real result. For the test to qualify an object for linking, the assigned validator must already have completed a successful check of that object when the test starts. Revalidating a correctly tested object is allowed. The linker cites the earlier validation that qualified the test. The same rule applies to every experimental condition. [Scorer](../benchmark/tools/sim_build.py) · [Tests of early, overlapping and repeated checks](../benchmark/tests/test_build_causality.py)

After each of the 24 initial build orders, we compared each object's recorded inputs with the shared artifacts actually produced. We exercised every order of rebuilding just the stale objects. All 112 trials linked four current objects, with 1,776 effects and zero violations. Sixteen trials rebuilt two modules and 96 rebuilt three. Across the trials, 128 objects retained their original build identity in the final link. For example, after A, C, B, D built, B and D could be validated and tested before C and A rebuilt. The v35 and v36 journals agree on the operations, objects and receipts in all 112 trials. In both versions every qualifying test in these trials started after its object's validation finished. With v36, reversing validation and testing for all four modules produces an uncertified link in each of the 24 initial orders. Unrelated modules can still validate and test concurrently.

The v36 simulator suite passed 330 tests, including 24 in `benchmark.tests.test_build_causality`. Run that module with `python -m unittest benchmark.tests.test_build_causality`. The two journals and exact simulator inputs are under `output/verification/10h-current-objects-20261123/`. The compressed v35 journal SHA-256 is `4f76c81ed4e605d6d3f9b6c36553294750c394bec7bf42bebb97e438d7cf9fd3`; the v36 digest is `4ffe557ada0c9fb01f04cf7f16e86313a1d93893c4e91ca30aaddf0c87eb91c8`. These trials ran the common simulator directly. A 10H ChoreoFix Wasm and live-agent qualification remains open.

A native 10H choreography exercises the two anonymous build slots and the four
shared inputs. A and B already contend for CORE_LIB, so either can use slot 0.
C and D already contend for API_TYPES and can use slot 1. The remaining inputs
leave two compatible pairs, A/C and B/D. Across two runtimes, each module
could start alone, and each compatible pair could acquire all six Endpoints in
either starting order before either build returned its resources. While the
first module held its three Endpoints, neither conflicting file emitted a
request frame. After the physical returns, a previously blocked file submitted
successfully. EPF replay accepted all eight captures (960 records).

In a separate common-world test, all twelve ordered pairs of distinct modules
were attempted with overlapping compile calls. The four compatible orders
all succeeded. In each of the other eight orders the second compile reported
the exhausted shared artifact and succeeded when retried after release. The
native fixture uses the original module argument bytes and supplies its own
completion replies. The 10H seven-guest workflow and its live-model evaluation
remain open. [Source hashes, captures and simulator results](10h-build-slots.json)

A builder must notify peers when it changes a shared input. The task gives each peer a channel for that notification. It does not require the peer to read the channel before another builder uses a free slot. We compared two implementations with the same seven wash guests. B and D built first. Before C submitted its first build, A and C read neither pair of notifications, the pair from B, the pair from D, or both pairs in either order. The retained implementation compiled C in all five cases. A candidate that coupled the notification to the return of the material Endpoint compiled C only in the two cases where both pairs had been read. We withdrew it. A separate wait for old notifications before validating D's replacement remains open. [Paired prefixes and object identities](10h-early-resubmission.json)

## Admission to a mechanism comparison

For each paired task, record which first contenders are legal, which independent effects may overlap, when the agent receives a reply, and how the same agent proceeds after an early or malformed request. Use the same legal and prohibited examples, simulator, prompt information, action interface, budget and deadlines on both arms. Exercise an early call followed by a corrected call in the same session and observe whether either call produced an effect. A blocked call, a recoverable error and a terminated run are different outcomes.

In the public `main` bridge checkpoint (`c70615f`), an early 9E eat returned a trial-wide failure. In the saved November 17 adversarial Wasm run (journal SHA-256 `770d288588f35baa91d0c4aa5dc5befe6208cdff7252c8ed95a6bfc2709b1100`), command 8 from A returned a shell permission error; the same guest later completed think and eat. Six domain calls were recorded across the three diners and the simulator reported completion and zero violations. The current [dining boundary test](../tools/runner/src/philosophers_boundary.rs) submits the early call through wash, checks the returned shell error and zero effects, then continues in the same guest. In the pinned latest TraceFix monitor (`36b4bd1`), the agent dispatcher catches a coordination protocol violation and returns a tool error; out-of-order operations can return corrective guidance. Its separate domain-tool dispatch handles an eat call. Rejecting a coordination message and rejecting a domain operation are distinct events. The same user-visible recovery still needs a paired trial before attributing an outcome difference to enforcement.

A procedure mismatch stays visible in the full task inventory. Such a pair can support a native-system comparison if labeled with its procedure, but is ineligible for an estimate attributed to enforcement alone. A resource acquisition optimization is a separate procedure change. These criteria apply before scored results are inspected.

In 10H, reading the result of B's replacement build can occur on either side of D's rebuild. With the same executable, guest, simulator and submitted objects, the early-read and late-read schedules each finished with 20 effects, 150 matched receipts, a successful link and zero scoring violations. In the late-read run, D's rebuilt object was ready at 14.39 s and B issued its read at 15.83 s. The shell kept the same paths in both runs. The compiler delivers the object to the compile file, the separate assessment file receives the verdict, and the builder returns the slot and materials. This is a scripted two-order comparison. The task still requires a live qualification. [Case records and build identity](10h-early-resubmission.json)

## Maintenance study

The following paired change requests are specified before any maintenance results. Each starts independently at a frozen revision of each system with a working, matched initial procedure.

| Task | Requested change | Acceptance observations in both arms |
| --- | --- | --- |
| 6E review | Require an additional independent approval for the exact candidate before merging. | Either approval can arrive first. One approval, duplicate approval by one reviewer, or approval of an earlier candidate is insufficient. The two current approvals permit one merge. |
| 16E deployment | After a failed deployment check, require a fresh successful check of the replacement artifact before deployment. | A stale success and a failed recheck both leave deployment unavailable. A successful recheck on the replacement permits deployment. |
| 9E dining | Starting from the same fixed order, admit any first diner while retaining both-fork exclusivity and progress to all three meals. | Exercise each of the six completed meal orders and competing neighbor requests. The common world records the forks held during each meal and checks completion. |

For the 9E ticket, record the upstream model's existing coverage separately. If matched starting implementations cannot be established, report the ticket as unmatched; do not charge either system for an artificial change. Freeze the initial programs, ticket text, acceptance cases, toolchain, editing budget and editor assignment before collecting results. Counterbalance system order across editors. Record unfinished attempts, the first failing observation and time spent.

The primary measure is the number of independently maintained authorization decisions whose definitions must change. Count two manual rules that can disagree about the same request as two sites, even in one file. Count references and generated artifacts separately. Two reviewers label the edits independently and record disagreements and their resolution. Include the edits to task-specific auditors, scripted guests and acceptance tests in the total change cost. Report those edits separately from global, localside, simulator and engine edits. Also report elapsed editing time and failed acceptance cases. Report each paired ticket individually. The completion rate or token use of an agent episode does not measure any of these quantities.

The [6E starting-procedure check](review-receipts.md#starting-procedure-for-the-maintenance-ticket) records the upstream model, the approvals observed in the Wasm runs, and the current scorer's judgments. The old score accepts one reviewer by design. The changed ticket needs a common observation of two distinct reviewers approving the same candidate before its merge in either implementation.

## Rechecking the four participant-order constraints

| Task | Observed freedom on the revised choreography | Evidence |
| --- | --- | --- |
| 1H | Each of A through G completed a first commit while the other developers were idle. A separate schedule overlapped three independent commits. | [Seven first-committer journals](../output/verification/1h-module-arrival-20261120/seven-first-commits.json) |
| 3E | Either author can write and update references first. The editor can review B before A starts research. Six scripted Wasm runs completed with 54 effects. Three live agents then chose A first and reviewed A before B finished updating references. Their run took 58.41 seconds, used 534,606 inclusive tokens, and passed EPF, the nine-effect audit and the common score. | [Six scripted runs](../output/verification/3e-author-order-20261120/same-run-audits/summary.json) · [Live audit](../output/verification/arbitration-live-20261120/3e-authors-audit.json) |
| 6M | Either approved feature can merge and pass CI before the peer starts. The ten-condition Wasm rerun checked 100 effects. In both one-feature-first cases a nonblocking read of the other publication returned control and the correct feature was subsequently checked. | [Wasm outcomes](../output/verification/arbitration-live-20261120/independent-reads/feature-delivery-rust-boundary-1795149056854127000/outcomes.json) |
| 6H | Seven Wasm guests exercised all six orders of three approved merges on one binary. In each trial CI probed a different, unpublished feature before receiving the first actual publication. CI completed in merge order, then the guests deployed and validated A, B, C. All six common scores were complete, with 126 audited effects, 92,628 EPF observations and zero violations in total. | [All six orders, audit counts and journal hashes](../output/verification/6h-merge-permutations-20261120/verified-orders.json) · [Interrupted live trial](../output/verification/arbitration-live-20261120/6h-independent-merge/interruption-reason.json) |

In a second depth-2 live 6H trial on the same Wasm and host executable, the CI participant tried nonblocking reads of all three publication files by 20.3 seconds. Each returned control. At 42.9 seconds it opened A's file in blocking mode. C merged at 110.6 seconds. The reviewer later waited for C's CI result, and A's read never returned. The trial reached its 1,800-second deadline after 14 effects. The common score was incomplete with zero recorded violations. This records a real failure to finish even though C was allowed to merge first. [Commands, merge time and journal hash](../output/verification/arbitration-live-20261120/6h-publication-choice-summary.json)

The simulator score, the permission to take an alternative order, and the order chosen by live agents are recorded per trial. These runs were unscored pilots.

## Inspecting the reference wafer in 15E

The original description has the integration engineer check film integrity and then etch uniformity. Neither tool takes the other instrument's reading as an input. We kept the requirement to complete both checks on the same aligned reference wafer and let the engineer choose the first instrument. The published task has five instrument tools. The common environment applies this change to every method.

In the [final inspection fragment](../src/tasks/wafer_fabrication/instruments.rs), the aligner lends the wafer Endpoint to the integration engineer. The holder's first typed request selects the branch. Each chamber receives the request and returns its actual result. Both branches return the same Endpoint after the second result.

Two native trials used the same compiled fragment and common environment v32. In each trial the runner issued 17 instrument calls before the loan, including a second thickness measurement before either other fabrication stream started. It then exercised the two final effects through the projected Endpoints. One trial used the original film–etch order and the other used etch–film. Both completed with 19 instrument effects and zero violations. For each final pair, EPF checked 28 records covering six accepted transfers. The test independently matched the two committed requests and both replies to the actual simulator calls, including arguments, results and their positions in the journal.

The evidence and source digests are under `output/verification/wafer-15e-20261119/`. These runs cover the native final inspection fragment. A six-agent wash trial and EPF verification of the upstream fabrication, measurement reports and final dispositions are still required for a 15E task qualification. No model calls or scored comparisons were made.

On November 20 the [two chamber receivers](https://github.com/hibanaworks/choreofix/commit/0481bfc)
were retested using the typed resource request as the sole input to each final
simulator effect. Both orders passed with six checked Endpoint send occurrences
and 28 EPF records per trial. The common score completed with zero violations.
The preceding 17 simulator calls were setup for this native fragment. Full
six-agent Wasm and live-model qualification of 15E remains open. The film-first
and etch-first journal SHA-256 digests are
`dfd6656802ea5f22248ec5048f46c64f0846c9b21a8083240d40bf853e0aa364`
and `253898335dc0ed2b1843c461f68306480cd18ae795d2f013b3f64c731bc0997b`.
