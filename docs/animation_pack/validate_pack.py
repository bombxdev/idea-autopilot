import json
from pathlib import Path
p=Path(__file__).parent
read=lambda n:json.loads((p/n).read_text(encoding='utf-8'))
rules=read('rules/all-rules.json'); ids={r['id'] for r in rules}; assert len(ids)==len(rules)
sources={s['id'] for s in read('research/source-registry.json')}
assert all(set(r['source_ids'])<=sources for r in rules)
for line in (p/'training/examples.jsonl').read_text(encoding='utf-8').splitlines(): assert json.loads(line)['output']['rule_id'] in ids
plan=read('examples/storyboard.json'); end=0; prev=None
for shot in plan['shots']:
    assert shot['duration']>0 and abs(shot['start']-end)<1e-8
    if prev is not None: assert shot['state_in']==prev
    prev=shot['state_out']; end=shot['start']+shot['duration']
assert abs(end-plan['duration'])<1e-8
try:
    import jsonschema
    jsonschema.validate(plan,read('schemas/storyboard.schema.json'))
except ImportError: print('Optional jsonschema not installed; schema validation skipped')
print(f'PASS: {len(rules)} rules; references, examples and sample timeline checks')
