---
description: Analyze a route/URL and produce a short, practical UI/UX plan (no implementation)
argument-hint: <route-or-url> [--os=<id>] [--fast] [screenshot paths] [context]
---

# /plan-ui

Design plan only. Never implement. Be concise: every line must help someone implement.

**Input:** `$ARGUMENTS`
- Route/URL (required).
- `--os=<id>`: work order number. If missing, take it from the git branch; if still unknown, ask once.
- `--fast`: only problems + changes (skip references and decisions file).
- Screenshots: optional. If given, use them as extra evidence; never required.
- Remaining text: context or constraints.

---

## 1. Detect the project

Read `CLAUDE.md` / `AGENTS.md` first: stack, UI framework, design system, conventions, language for docs. Follow them. Don't assume Bootstrap or any other framework.
Also read `docs/ui-decisions.md` if it exists (reusable decisions: palette, badges, tables, spacing) and stay consistent with it.

## 2. Inspect (code only, no live browser)

Route → controller/action → template/component → JS/CSS → reusable components → endpoints/data → forms, tables, filters, modals, actions → permissions/validations.
External URL: use only what is visible; state limits, don't invent.

## 3. Analyze (evidence-based, brief)

Information priority · visual hierarchy · cognitive load · interaction · semantic color (never color alone) · UX writing · accessibility · **responsive (always: desktop, tablet, mobile)**.

Always run the **visual noise audit** and the **design principles** below; list only the findings that lead to a change.

### Visual noise audit (clean, attractive, calm)

For each screen count and question every element competing above the main task:
- **One primary action** per view; the rest secondary/tertiary. Irreversible actions never look like reversible ones.
- **Remove before adding:** duplicated titles, labels that repeat the data, borders + stripes + shadows together, redundant counters, badges and chips that nobody filters by. Prefer 1 filter control over 3.
- **Group and separate with space**, not boxes: hairline dividers (`#eceff1`) instead of full table grids; zebra and vertical borders only if they help reading.
- **Progressive disclosure:** long help, secondary data and rare actions go in a collapsible, dropdown or modal; the first screen shows only what, how much and what next.
- **Status in one place:** state, deadline and progress live together, not in three widgets.
- **Dense lists:** one cell with name + muted second line (brand · description) instead of many narrow columns; same structure on every width when possible.
- **Mobile-first rows:** touch targets ≥ 44 px, no horizontal scroll, sticky action bar that does not cover content.

### Colour (theory applied)

- Balance ≈ 60 % neutral (white / very light grey), 30 % secondary (slate ink, borders), 10 % a single accent (the system's blue). More colours = more noise.
- Semantic colour is reserved: green = done/ready, orange = attention, red = error/shortage; never decorative, never the only signal (always icon + text).
- Contrast: text ≥ 4.5:1, large text and UI components ≥ 3:1, visible focus ring ≥ 3:1 (WCAG 2.2). AdminLTE greens/oranges as text need darker tones.
- Motion is optional: transitions only under `prefers-reduced-motion: no-preference`.

### UX writing and motivation

- Short, concrete, in the user's words; verb-first buttons that name the result ("Publicar", "Cargar 82 cantidades"); no «Sí/No», no «!!!».
- Frame positively and give the next step: "Por contar (12)" over "Faltan 12"; "No encontramos «x». Pruebe con otra palabra." over "Sin resultados".
- Show progress honestly (goal-gradient): real "X de N" plus a short, encouraging line by stage; do not fake a head start. Avoid a progress bar on very short tasks.
- Celebrate completion once and quietly (icon + one sentence), then show the next action.
- Errors: say what happened, why and how to fix it; prevent first (constraints, inline validation), then explain.
- Don't rename business terms for style.

### Design principles to check (from the reference books)

*The Design of Everyday Things* (signifiers, feedback, constraints, error prevention, mapping) · *Don't Make Me Think* (self-evident screens, omit needless words, trunk test: where am I, what is this, what can I do) · *100 Things Every Designer Needs to Know About People* (recognition over recall, chunking, visible progress, F-pattern reading, less to read) · *Smashing UX Design* (short forms, inline validation, clear actions) · *Lean UX / UX Team of One / UX for Beginners* (state hypotheses, validate with 1–3 real users, cheapest test first). Use them as checks from general knowledge; don't quote or cite pages.

## 4. References (skip with `--fast`)

2–4 WebSearch/WebFetch queries for the **page type** (e.g. "data table filters UX").
- Prefer NN/g, the project's own design system docs, WCAG, Material/HIG/GOV.UK, Baymard.
- No inspiration galleries unless asked.
- Per reference: URL + principle + how it applies. Paraphrase.
- Discard what conflicts with the project's design or business flow.
- Useful sources already used: Laws of UX (goal-gradient), Irrational Labs (when progress bars backfire), WCAG 2.2 / Texas DIR contrast guide, Smart Interface Design Patterns (bulk import: validate before applying, row-level errors), Shopify POS number field (numeric keyboard for counts).
- If search is unavailable, say so and use standard heuristics.

## 5. Rules

- Evolve the existing look; reuse existing components; no new libraries, routes, APIs or business rules.
- Don't remove information; use progressive disclosure.
- Don't rename business terms without reason.
- Keep UI changes separate from logic changes.
- Simplify by removal and grouping before adding any new element; every added control must replace or justify another.
- Keep the system palette (slate `#222d32`, blue `#3c8dbc`); no new colours except semantic tints with passing contrast.
- Prefer a short first-time guide («¿Cómo…?» collapsible) over permanent instructions.

## 6. Questions

Only if the answer changes layout, workflow or scope and can't be inferred from code. Max 3. If critical, stop and ask before writing the plan.

## 7. Output

Save to `docs/os-<id>/UI-PLAN-<Page>.md`. Create the folder if needed. If the file exists, show differences and ask before overwriting.
Language: the one set in CLAUDE.md/AGENTS.md, else the user's.
Omit sections that don't apply.

```markdown
# UI Plan — <Page>
Route · Module · Files (template/JS/CSS) · Stack

## Purpose
1–2 lines: who uses it, what for.

## Problems
| Pri | Problem | Evidence |

## Changes
Per component: current → change (visual, interaction, responsive, a11y). Include UX writing as `old → new`.
Mark what is **removed or merged** to reduce noise, and the single primary action of the view.

## References
| URL | Principle | Applied as |

## Don't change
Routes, permissions, filters, validations, actions, APIs, business rules.

## Tasks
Ordered, with files: structure → hierarchy → styling → states → responsive → a11y → validation.

## Checklist
- [ ] Functionality intact
- [ ] Desktop / tablet / mobile
- [ ] Contrast, focus, keyboard
- [ ] One primary action; no redundant elements (noise audit)
- [ ] Colour: neutral base + one accent; green/orange/red only as semantics, with icon + text
- [ ] Copy: short, positive, next step given; errors explain and prevent
- [ ] Empty / loading / error states

## Open questions
```

## 8. Reusable decisions (skip with `--fast`)

If the plan sets a pattern that other pages should follow (status badges, table style, spacing, button hierarchy), add 1 line to `docs/ui-decisions.md`. Don't duplicate existing lines.

## 9. Final response

```text
Plan: docs/os-<id>/UI-PLAN-<Page>.md
Focus: <one line> · Open questions: <n>
```
If critical questions remain: list them (max 3) and wait.