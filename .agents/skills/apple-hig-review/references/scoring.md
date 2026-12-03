# Apple Design scoring contract

Use this contract whenever the user asks for a score, acceptance decision, or
formal design review. It prevents mandatory failures from being hidden inside a
high average and makes every result traceable to evidence.

## 1. Unit of assessment

Score every applicable checklist item, not only each broad topic. Derive a
stable rule ID from its location:

`<reference-file>:<section-slug>:check-<two-digit ordinal>`

Example: `foundations:color:check-03`. Keep the same ID when repeating an
audit. If the normative order changes during an explicit standard update,
record the old-to-new mapping in the update notes.

Mark a rule `N/A` only when the reviewed surface truly cannot exercise it.
Include one sentence explaining why. Do not use `N/A` for missing evidence.

## 2. Choose exactly one scoring type

### GATE — mandatory pass/fail

Use `GATE` when either condition holds:

1. The topic is color, dark mode, typography/legibility, accessibility,
   inclusion, keyboard/focus, input redundancy, hit targets, control labeling,
   privacy/transparency, or destructive/data-loss safety.
2. The rule uses mandatory language or a measurable floor: *must*, *never*,
   *minimum*, *maximum*, *required*, *only*, WCAG thresholds, platform asset
   specifications, or equivalent wording.

Allowed results:

- `PASS`: direct evidence proves the rule in every required context.
- `FAIL`: direct evidence proves at least one violation.
- `NOT VERIFIED`: evidence or a required context is missing.
- `N/A`: the rule cannot apply, with justification.

`NOT VERIFIED` is not a pass. Light-only evidence cannot pass a both-themes
rule; code inspection alone cannot pass a runtime keyboard-flow rule.

### SCORE — recommendatory quality

Use `SCORE` only for guidance expressed as *prefer*, *consider*, *typically*,
*recommended*, or a qualitative design judgment without a mandatory floor.
Score in 0.5 increments from 0 to 10:

| Score | Evidence-based meaning |
|---:|---|
| 0 | Missing, unusable, or directly harmful |
| 2 | Major contradiction; the intended benefit is mostly absent |
| 4 | Weak and inconsistent; substantial redesign needed |
| 6 | Acceptable baseline with visible gaps |
| 8 | Strong, consistent implementation; only minor refinement remains |
| 10 | Exemplary in all tested contexts, with no meaningful improvement found |

Do not award 10 for lack of findings. A 10 requires affirmative evidence. Add
a concrete fix or improvement for every score below 8.

When a recommendation contains a hard sub-rule, split it into two rows rather
than averaging them: one `GATE` row for the hard floor and one `SCORE` row for
the quality judgment.

## 3. Evidence

Every non-`N/A` row needs evidence:

- code: clickable `file:line` reference;
- visual: screenshot and state/theme/viewport;
- behavior: tested steps plus observed result;
- measurement: tool, input pair, and numeric output;
- document: product requirement or token contract and exact section.

Prefer two evidence types for high-risk gates. State environments not tested.
Do not infer runtime behavior solely from a component name or design mock.

## 4. Aggregation and verdict

Gate results are never converted to numbers and never included in the 0–10
average.

For `SCORE` rows, use equal weight unless the user or product contract supplies
weights. Report the arithmetic mean to one decimal place and show the number of
scored rules. Never invent weights after seeing results.

Verdict:

- `PASS`: every applicable gate passes and recommendation average is at least
  8.0, or there are no applicable scored recommendations.
- `CONDITIONAL`: every applicable gate passes and recommendation average is
  6.0–7.9.
- `FAIL`: any gate fails, or all gates pass but recommendation average is below
  6.0.
- `INCOMPLETE`: no gate fails, but at least one applicable gate is
  `NOT VERIFIED`.

If both a failure and unverified gates exist, report `FAIL` and list the
unverified scope separately. A high score never changes a gate-driven verdict.

## 5. Required report schema

```markdown
## Apple Design review — <scope>

Verdict: PASS | CONDITIONAL | FAIL | INCOMPLETE
Recommendation score: <0–10 to one decimal> (<n> scored rules) | N/A
Gates: <pass>/<applicable> passed; <fail> failed; <not verified> not verified

| Rule ID | Specification | Type | Result | Evidence | Fix |
|---|---|---|---|---|---|
| foundations:color:check-01 | Use semantic color tokens | GATE | PASS | `file:line` | — |
| controls:toolbars:check-02 | Keep toolbar hierarchy restrained | SCORE | 7.0/10 | screenshot | Reduce competing actions |

N/A: <rule ID and reason>
Verified contexts: <themes, sizes, inputs, assistive tech, platforms>
Not verified: <explicit gaps>
```

Sort failed gates first, then unverified gates, then low-to-high scored rows,
then passed gates. Keep passed rows; traceability requires the complete
applicable set, not just findings.
