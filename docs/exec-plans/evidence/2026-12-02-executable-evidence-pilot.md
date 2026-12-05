# Executable evidence pilot: validator self-tests (Issue #337)

*2026-12-02T16:32:05Z by Showboat 0.6.1*
<!-- showboat-id: 4eca1c4a-23eb-403f-a82e-7444630f27f3 -->

Offline positive and negative checks for scripts/validate_agent_plan.py at the pilot revision. Every block is deterministic, offline and credential-free. Re-run with: showboat verify docs/exec-plans/evidence/2026-12-02-executable-evidence-pilot.md

```bash
python3 -m unittest discover -s tests -p 'test_agent_plan.py' 2>&1 | grep -E '^(Ran |OK|FAILED)' | sed -E 's/in [0-9.]+s/in <time>s/'
```

```output
Ran 29 tests in <time>s
OK
```

Negative check: a PR body without the mandatory Issue and Plan metadata lines must be rejected by the validator. The exit status is asserted inside the block so that a regression (validator accepting an untraceable PR) fails this document.

```bash
printf 'body without metadata\n' | python3 -c "
import sys; sys.path.insert(0, 'scripts')
import validate_agent_plan as v
try:
    v.parse_metadata(sys.stdin.read()); print('UNEXPECTED: accepted')
except v.IntegrityError as e:
    print('rejected as expected:', e)
"
```

```output
rejected as expected: PR must have exactly one Issue: metadata line
```
