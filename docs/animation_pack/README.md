# AI Animation Knowledge Pack v1.0
ชุดอ้างอิงสำหรับ AI Coding Agent และระบบสร้างวิดีโอสั้น 2D/2.5D เป็นค่าเริ่มต้น (ปรับใช้ 3D ได้)

## Start here
1. Extract ZIP into a separate folder in your engine repository; do not overwrite existing AGENTS.md.
2. Tell your agent: Read animation_pack/AGENTS.md and MASTER_INSTRUCTIONS.md; audit my engine and map rules to existing modules before editing.
3. Use rules/all-rules.json for retrieval; per-category files are duplicates for convenience, not extra training samples.
4. Use training/examples.jsonl as synthetic few-shot examples; convert to provider-specific format and expand/validate before fine-tuning. Loading files does not train weights.
5. Run `python validate_pack.py` from this folder; this checks sample structure and continuity only, not actual video.

Research references are links, not bundled papers. Selected abstracts/metadata verified; remaining candidate sources need verification. Rules are original engineering adaptations. No copyrighted movie footage, scripts or motion datasets are bundled. No renderer integration or empirical evaluation has been done.
