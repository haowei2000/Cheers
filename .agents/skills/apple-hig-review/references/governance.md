# Design-standard governance and provenance

The reference files in this skill are a maintained design baseline. Product
audits consume the baseline; they do not rewrite it.

## Protected baseline

The following files are normative and integrity-checked:

- `foundations.md`
- `patterns.md`
- `components.md`
- `controls.md`
- `interaction.md`

`scoring.md` defines how to evaluate the baseline. `SKILL.md` routes work.
Ordinary audits may not modify any of them. Store audit output in the user's
requested location outside this skill directory.

## Source policy

Use Apple's official HIG as the primary source:

- HIG home: https://developer.apple.com/design/human-interface-guidelines/
- Design principles: https://developer.apple.com/design/human-interface-guidelines/design-principles
- Foundations: https://developer.apple.com/design/human-interface-guidelines/foundations
- Patterns: https://developer.apple.com/design/human-interface-guidelines/patterns
- Components: https://developer.apple.com/design/human-interface-guidelines/components
- Inputs: https://developer.apple.com/design/human-interface-guidelines/inputs

Core foundation pages used directly include Accessibility, App icons, Color,
Layout, Materials, and Typography under the same HIG base URL. Last verified:
2026-12-03.

Do not copy the full Apple documentation. Preserve concise, task-oriented
distillation, numeric specifications, platform distinctions, source URLs, and
the date checked. Mark web translations as translations rather than Apple
native requirements.

## Authorized update procedure

Update the protected baseline only when the user explicitly asks to update the
standard, or when the task itself is maintenance of this skill.

1. Read the current official Apple page and its change log.
2. Identify exactly which local rule changed and whether it is Apple-native,
   web-translated, or project-specific.
3. Edit the smallest relevant reference; never weaken an unchanged hard floor.
4. Review the diff for accidental deletions and duplicated/conflicting rules.
5. Update the `Last verified` date above when official sources were checked.
6. Refresh `.reference-integrity.sha256` deliberately, then run
   `python3 scripts/check_reference_integrity.py` and the skill quick
   validator.
7. Report the source, root change, and why existing consumers remain correct.

The integrity manifest detects accidental edits; it is not proof that a new
rule is correct. Updating hashes without reviewing the normative diff defeats
the protection and is prohibited.
