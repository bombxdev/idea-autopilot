# Research-driven animation workflow
1. Read the existing project, renderer, asset library, timeline and model interfaces. Map supported capabilities and limitations.
2. Generate original premise, character goals, causal beats, optional twist and fair clues. Avoid copying films. For film inspiration use abstract techniques: silent physical comedy, visual storytelling, hidden truth, nonlinear reveal.
3. Create screenplay and storyboard using schemas/storyboard.schema.json. Choose 15–90 seconds according to request; allocate duration from actual dialogue/action, not fixed percentages.
4. Resolve layout, blocking, camera, and motion rules; use stable asset IDs, normalized screen coordinates (origin top-left), seconds, explicit depth and state continuity. Adapt to renderer conventions; never invent supported motion IDs.
5. Plan audio and edit rhythm. Validate actual TTS duration, contacts, safe areas and shot state boundaries. Do not silently replace missing assets; flag or replan.
6. Run schema and timeline validation, renderer-specific collision and asset checks, then preview. Evaluate with rubric and human review. Fix failing hard gates before release.
7. Record rule IDs, evidence, assumptions, exceptions, test results and remaining gaps. Use RAG/rules/few-shot first; fine-tune only if a measured gap and rights-cleared dataset justify it.
Priority: hard technical constraints > explicit user intent > story clarity > stylistic defaults. Proposed rules are not universal laws. Never claim engagement gains without measurement.
