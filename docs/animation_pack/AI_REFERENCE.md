# AI Animation Engine — consolidated reference

# Research-driven animation workflow
1. Read the existing project, renderer, asset library, timeline and model interfaces. Map supported capabilities and limitations.
2. Generate original premise, character goals, causal beats, optional twist and fair clues. Avoid copying films. For film inspiration use abstract techniques: silent physical comedy, visual storytelling, hidden truth, nonlinear reveal.
3. Create screenplay and storyboard using schemas/storyboard.schema.json. Choose 15–90 seconds according to request; allocate duration from actual dialogue/action, not fixed percentages.
4. Resolve layout, blocking, camera, and motion rules; use stable asset IDs, normalized screen coordinates (origin top-left), seconds, explicit depth and state continuity. Adapt to renderer conventions; never invent supported motion IDs.
5. Plan audio and edit rhythm. Validate actual TTS duration, contacts, safe areas and shot state boundaries. Do not silently replace missing assets; flag or replan.
6. Run schema and timeline validation, renderer-specific collision and asset checks, then preview. Evaluate with rubric and human review. Fix failing hard gates before release.
7. Record rule IDs, evidence, assumptions, exceptions, test results and remaining gaps. Use RAG/rules/few-shot first; fine-tune only if a measured gap and rights-cleared dataset justify it.
Priority: hard technical constraints > explicit user intent > story clarity > stylistic defaults. Proposed rules are not universal laws. Never claim engagement gains without measurement.

# Animation

## R001 — Squash and stretch
When: deformable impact

Do: compress along impact axis and compensate perpendicular scale; restore shape

Good: ball flattens then rebounds

Avoid: ball remains flattened

Check: shape recovers and volume proxy stays bounded

## R002 — Anticipation
When: readable deliberate action

Do: show preparation pose before main action unless surprise requires concealment

Good: bend before jump

Avoid: idle instantly becomes airborne

Check: preparation precedes action

## R003 — Staging
When: important action

Do: make silhouette and focal action legible

Good: hand holding key separated from body

Avoid: key hidden behind torso

Check: focal action visible

## R004 — Pose to pose
When: planned action

Do: define start, extreme, contact and recovery poses then interpolate

Good: jump has takeoff and landing

Avoid: random intermediate poses

Check: key poses ordered

## R005 — Follow through
When: body stops with flexible appendages

Do: allow dependent parts to settle after core stops

Good: scarf settles after halt

Avoid: scarf freezes instantly

Check: dependent motion decays

## R006 — Slow in and out
When: controlled movement

Do: choose easing suited to force and intent

Good: gentle reach accelerates then slows

Avoid: robotic constant speed for gentle reach

Check: velocity transition appropriate

## R007 — Arcs
When: joint or thrown object moves

Do: use curved path consistent with pivot or gravity

Good: hand swings on shoulder arc

Avoid: hand moves through torso

Check: path respects reach

## R008 — Secondary action
When: primary action is clear

Do: add subordinate gesture without stealing focus

Good: walking with small arm swing

Avoid: large unrelated dance during dialogue

Check: primary action remains clear

## R009 — Timing
When: action conveys weight or mood

Do: select duration based on intent and mass; preview at playback speed

Good: heavy box lifts slowly

Avoid: heavy and light objects identical timing

Check: timing supports intent

## R010 — Exaggeration
When: stylized emotional beat

Do: amplify readable pose while preserving identity

Good: wide eyes at reveal

Avoid: face becomes unrelated character

Check: identity preserved

## R011 — Solid drawing
When: pose or rotation

Do: preserve proportions, volume and support

Good: feet support leaning body

Avoid: body changes size randomly

Check: rig proportions consistent

## R012 — Appeal
When: character design or pose

Do: prefer readable intentional shapes and expressions

Good: clear asymmetric silhouette

Avoid: unreadable tangled silhouette

Check: reviewer recognizes intent
# Audio

## R034 — Dialogue timing
When: spoken line

Do: fit actual TTS duration within shot or extend/replan

Good: speech ends before cut

Avoid: speech clipped midword

Check: audio interval inside timeline

## R035 — Sound cues
When: visible event

Do: synchronize cue with relevant contact or reveal; allow deliberate offset

Good: impact cue at landing

Avoid: impact sound before jump without intent

Check: sync within configured tolerance

## R036 — Silence and music
When: emotional beat

Do: leave room for reaction; duck music under speech

Good: brief silence before reveal

Avoid: music masks dialogue

Check: speech intelligible
# Camera

## R021 — Shot selection
When: new setting or detail

Do: use wide for orientation, closer framing for meaningful details

Good: wide then insert of clue

Avoid: random zoom hides action

Check: shot has narrative purpose

## R022 — Dialogue coverage
When: two speakers

Do: maintain screen direction and eyeline; motivate axis crossing

Good: consistent shot reverse shot

Avoid: unmotivated left-right flip

Check: axis consistency checked

## R023 — Camera movement
When: subject or emphasis changes

Do: move for story reason; avoid constant motion

Good: push in on recognition

Avoid: continuous zoom on idle scene

Check: motion purpose declared
# Editing

## R037 — Pacing
When: sequence assembled

Do: allocate time for comprehension and reaction, cut on meaningful changes

Good: hold reveal long enough to read

Avoid: rapid cuts obscure clue

Check: review at target speed

## R038 — Continuity
When: shot boundary

Do: preserve identity, props, position and state unless transition explains change

Good: door remains open next shot

Avoid: door resets without explanation

Check: end/start state match

## R039 — Loop ending
When: loop requested

Do: connect final frame or narrative beat to opening deliberately

Good: last bell motivates opening

Avoid: abrupt unrelated restart

Check: loop connection visible
# Layout

## R017 — Spatial relations
When: objects have relative positions

Do: resolve on, inside, behind, near using bounds and depth

Good: cup rests on table

Avoid: cup floats above table

Check: support and depth constraints pass

## R018 — Visual hierarchy
When: multiple objects compete

Do: prioritize story focus with scale, contrast and negative space

Good: clue clear against plain wall

Avoid: clue buried in clutter

Check: focus legibility reviewed

## R019 — Vertical safe area
When: portrait video

Do: reserve configurable overlay margins and keep key action inside safe bounds

Good: face and captions avoid UI

Avoid: ending cropped by UI

Check: safe bounds pass

## R020 — Blocking
When: two characters interact

Do: maintain readable silhouette and facing direction

Good: speakers face each other

Avoid: both face away without intent

Check: gaze and occlusion reviewed
# Motion

## R013 — Walk cycle
When: character walks

Do: alternate planted feet and shift weight; match root speed to stride

Good: foot stays fixed during stance

Avoid: foot slides on floor

Check: stance drift within configured tolerance

## R014 — Jump
When: character jumps

Do: prepare, launch, airborne, land, recover; ground contact constraints

Good: land on floor then settle

Avoid: teleport to ground

Check: ordered phases and no ground penetration

## R015 — Reach and grasp
When: object interaction

Do: align hand with target then attach at contact and release explicitly

Good: cup follows hand after grasp

Avoid: cup follows before touch

Check: attachment begins at contact

## R016 — Idle and reaction
When: character is waiting

Do: small breathing and gaze shifts; react after stimulus

Good: looks toward falling object

Avoid: reacts before unseen event

Check: reaction causally follows stimulus
# Story

## R026 — Goal and conflict
When: story begins

Do: give protagonist a concrete objective and obstacle

Good: robot wants to return key but door locks

Avoid: unrelated random events

Check: goal and obstacle identifiable

## R027 — Turning points
When: plot progresses

Do: change character decisions through causal beats

Good: failed attempt forces new approach

Avoid: setback unrelated to objective

Check: each beat has consequence

## R028 — Short hook
When: opening beat

Do: establish intriguing action or question quickly without misleading promise

Good: mysterious moving box

Avoid: long unrelated introduction

Check: opening relates to payoff

## R029 — Twist and clue
When: twist requested

Do: define audience belief, truth, fair clue and reveal before drafting

Good: chasing robot returns lost lunch

Avoid: unrelated alien appears at end

Check: reveal reinterprets earlier evidence

## R030 — Comedy escalation
When: physical comedy

Do: repeat a recognizable pattern with increasing stakes then variation

Good: three attempts with surprising third

Avoid: identical gag repeated without change

Check: variation and payoff identifiable

## R031 — Emotional arc
When: story has emotional goal

Do: track emotion per beat and justify changes by events

Good: fear becomes relief after discovery

Avoid: joy appears without stimulus

Check: emotion changes have causes

## R032 — Visual storytelling
When: silent cartoon

Do: communicate goal through visible actions and reactions

Good: empty bowl then search for food

Avoid: essential motive only in narration

Check: mute-view comprehension review

## R033 — Originality
When: film-inspired request

Do: extract general technique and create independent plot, characters and dialogue

Good: original mistaken-identity gag

Avoid: copy recognizable scene verbatim

Check: no borrowed protected expression
# Storyboard

## R024 — Context history
When: next shot planned

Do: carry prior world state and visual information into next shot

Good: held cup remains held

Avoid: cup vanishes between cuts

Check: state continuity passes

## R025 — Shot contract
When: scene decomposed

Do: assign purpose, duration, camera, visible actions, audio and end state

Good: reaction shot has clear duration

Avoid: shot has no action or purpose

Check: all required fields present
# Research registry

- S01: [Lasseter (1987), Principles of Traditional Animation Applied to 3D Computer Animation](https://users.cs.northwestern.edu/~animation/Lasseter_1987.pdf) — metadata and abstract verified
- S02: [He, Cohen & Salesin (1996), The Virtual Cinematographer](https://grail.cs.washington.edu/wp-content/uploads/2015/08/he-1996-tvc.pdf) — abstract verified
- S03: [Tian, Yang & Wu (2025), Script-to-Storyboard](https://www.sciopen.com/article/10.26599/CVM.2025.9450322) — publisher abstract verified
- S04: [Papalampidi, Keller & Lapata (2019), Movie Plot Analysis via Turning Point Identification](https://aclanthology.org/D19-1180/) — abstract verified
- S05: [Reagan et al. (2016), Emotional Arcs](https://doi.org/10.1140/epjds/s13688-016-0093-1) — candidate; verify
- S06: [HumanML3D](https://github.com/EricGuo5513/HumanML3D) — candidate; verify
- S07: [MovieNet](https://movienet.github.io/) — candidate; verify
- S08: [Twist-Centred Story Generation](https://aisb.org.uk/wp-content/uploads/2019/12/AISB02_Creativity.pdf#page=91) — candidate; verify
- S09: [Reviewing and Updating the 12 Principles of Animation](https://doi.org/10.1177/1746847720969919) — candidate; verify
- S10: [CineScale](https://doi.org/10.1016/j.dib.2021.107002) — candidate; verify
- S11: [MovieShots](https://movienet.github.io/projects/eccv20shot.html) — candidate; verify
- S12: [Sc2St repository](https://github.com/hopeisme/Sc2St) — repository verified; underlying video access required

Only metadata/abstract or repository descriptions were checked for selected sources. No full-text review or dataset license audit is claimed. All rules below are proposed engineering adaptations, not validated research findings.
